use super::*;

#[test]
fn share_invite_manage_access_realtime_follow_and_report() {
    let mut s = Session::blank();

    // 邀请协作者
    let inv1 = ok(
        &mut s,
        "share.invite",
        json!({"email": "alice@example.com", "role": "editor", "message": "一起编辑"}),
    );
    assert_eq!(inv1["role"], "editor");
    assert_eq!(inv1["collaboratorCount"], 1);

    let inv2 = ok(
        &mut s,
        "share.invite",
        json!({"email": "bob@example.com", "role": "viewer"}),
    );
    assert_eq!(inv2["collaboratorCount"], 2);

    // 重复邀请更新角色
    let inv_upd = ok(
        &mut s,
        "share.invite",
        json!({"email": "bob@example.com", "role": "editor"}),
    );
    assert_eq!(inv_upd["updated"], true);
    assert_eq!(inv_upd["collaboratorCount"], 2);

    // 非法邮箱与角色拒绝
    assert!(matches!(
        run(&mut s, "share.invite", json!({"email": "bad-email"})),
        Err(CommandError::BadArgs(_))
    ));
    assert!(matches!(
        run(
            &mut s,
            "share.invite",
            json!({"email": "c@example.com", "role": "admin"})
        ),
        Err(CommandError::BadArgs(_))
    ));

    // 管理访问权限
    let set_owner = ok(
        &mut s,
        "share.manageAccess",
        json!({"action": "setRole", "email": "alice@example.com", "role": "owner"}),
    );
    assert_eq!(set_owner["role"], "owner");

    // 不能移除唯一所有者
    assert!(matches!(
        run(
            &mut s,
            "share.manageAccess",
            json!({"action": "remove", "email": "alice@example.com"})
        ),
        Err(CommandError::BadArgs(_))
    ));

    // 转让所有权并移除旧所有者
    let xfer = ok(
        &mut s,
        "share.manageAccess",
        json!({"action": "transferOwner", "email": "bob@example.com"}),
    );
    assert_eq!(xfer["owner"], "bob@example.com");

    // 实时协作
    let rt = ok(
        &mut s,
        "share.realtime",
        json!({"enabled": true, "showCursors": true}),
    );
    assert_eq!(rt["enabled"], true);
    assert_eq!(rt["onlineCount"], 3);

    // 跟随协作者视角
    let fv = ok(
        &mut s,
        "share.followView",
        json!({"collaborator": "bob@example.com"}),
    );
    assert_eq!(fv["following"], true);
    assert_eq!(fv["collaborator"], "bob@example.com");

    assert!(matches!(
        run(
            &mut s,
            "share.followView",
            json!({"collaborator": "nobody@example.com"})
        ),
        Err(CommandError::BadArgs(_))
    ));

    let fv_off = ok(&mut s, "share.followView", json!({"enabled": false}));
    assert_eq!(fv_off["following"], false);

    // 移除协作者
    let rem = ok(
        &mut s,
        "share.manageAccess",
        json!({"action": "remove", "email": "alice@example.com"}),
    );
    assert_eq!(rem["removed"], true);
    assert_eq!(rem["count"], 1);

    // 举报云端内容
    let rpt = ok(
        &mut s,
        "share.report",
        json!({"reason": "spam", "detail": "广告链接", "targetId": "cloud-1"}),
    );
    assert_eq!(rpt["status"], "submitted");
    assert_eq!(rpt["totalReports"], 1);
}

#[test]
fn cloud_save_upload_my_works_starred_and_trash() {
    let mut s = Session::blank();

    // 保存到我的导图
    let saved = ok(
        &mut s,
        "cloud.saveToCloud",
        json!({"space": "myWorks", "folder": "/项目", "title": "产品规划"}),
    );
    let f1 = saved["fileId"].as_str().unwrap().to_string();
    assert_eq!(saved["space"], "myWorks");
    assert_eq!(saved["revision"], 1);

    // 同名保存递增修订号且复用 fileId
    let saved2 = ok(
        &mut s,
        "cloud.saveToCloud",
        json!({"space": "myWorks", "folder": "/项目", "title": "产品规划"}),
    );
    assert_eq!(saved2["fileId"], f1);
    assert_eq!(saved2["revision"], 2);

    // 团队空间缺少 teamId 拒绝
    assert!(matches!(
        run(&mut s, "cloud.saveToCloud", json!({"space": "team"})),
        Err(CommandError::BadArgs(_))
    ));

    // 上传本地文件到团队
    let dir = TempDir::new("cloud-upload");
    let local_file = dir.path("arch.xmind");
    std::fs::write(&local_file, b"mock-xmind-bytes").unwrap();
    let up = ok(
        &mut s,
        "cloud.uploadLocal",
        json!({
            "teamId": "team-alpha",
            "path": local_file,
            "title": "架构设计",
            "folder": "/技术"
        }),
    );
    let f2 = up["fileId"].as_str().unwrap().to_string();
    assert_eq!(up["uploaded"], true);
    assert_eq!(up["byteSize"], 16);

    // 我的导图：新建文件夹、搜索、排序
    let fld = ok(
        &mut s,
        "cloud.myWorks",
        json!({"action": "createFolder", "folder": "归档"}),
    );
    assert!(fld["folders"].as_array().unwrap().contains(&json!("/归档")));

    let search = ok(
        &mut s,
        "cloud.myWorks",
        json!({"action": "search", "query": "架构", "sort": "name"}),
    );
    assert_eq!(search["count"], 1);
    assert_eq!(search["files"][0]["id"], f2);

    // 收藏与取消收藏
    let st = ok(&mut s, "cloud.starred", json!({"fileId": f1}));
    assert_eq!(st["starred"], true);
    let st_list = ok(&mut s, "cloud.starred", json!({"action": "list"}));
    assert_eq!(st_list["count"], 1);
    let st_off = ok(
        &mut s,
        "cloud.starred",
        json!({"action": "remove", "fileId": f1}),
    );
    assert_eq!(st_off["starred"], false);

    // 回收站：移入、列表、还原、移入、清空
    ok(
        &mut s,
        "cloud.trash",
        json!({"action": "move", "fileId": f1}),
    );
    let trash_list = ok(&mut s, "cloud.trash", json!({"action": "list"}));
    assert_eq!(trash_list["count"], 1);
    ok(
        &mut s,
        "cloud.trash",
        json!({"action": "restore", "fileId": f1}),
    );
    assert_eq!(
        ok(&mut s, "cloud.trash", json!({"action": "list"}))["count"],
        0
    );

    ok(
        &mut s,
        "cloud.trash",
        json!({"action": "move", "fileId": f2}),
    );
    let emptied = ok(&mut s, "cloud.trash", json!({"action": "empty"}));
    assert_eq!(emptied["removedCount"], 1);
}
