use super::*;

#[test]
fn print_gantt_and_watermark() {
    let dir = TempDir::new("print-gantt");
    let mut s = Session::blank_seeded(131);
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "需求评审");
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": t1, "progress": 50 }),
    );

    let wm = ok(
        &mut s,
        "print.watermark",
        json!({ "enabled": true, "size": "large", "tone": "dark", "text": "DRAFT" }),
    );
    assert_eq!(wm["enabled"], true);
    assert_eq!(wm["size"], "large");
    assert_eq!(wm["tone"], "dark");
    assert!(run(&mut s, "print.watermark", json!({ "size": "huge" })).is_err());

    let pdf_path = dir.path("gantt.pdf");
    let pg = ok(&mut s, "print.gantt", json!({ "path": pdf_path }));
    assert_eq!(pg["tasks"], 1);
    assert!(std::fs::read(&pdf_path).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn share_collaborate_email_menu_gallery_social_links_and_publish() {
    let mut s = Session::blank_seeded(132);

    let col = ok(
        &mut s,
        "share.collaborate",
        json!({ "emails": ["a@example.com", "b@example.com"], "role": "editor" }),
    );
    assert_eq!(col["collaborating"], true);
    assert_eq!(col["count"], 2);
    assert!(
        run(
            &mut s,
            "share.collaborate",
            json!({ "emails": ["not-an-email"] })
        )
        .is_err()
    );

    let em = ok(
        &mut s,
        "share.email",
        json!({ "to": "team@example.com", "subject": "周报导图", "format": "pdf" }),
    );
    assert_eq!(em["queued"], true);
    assert_eq!(em["format"], "pdf");
    assert!(run(&mut s, "share.email", json!({ "to": "bad" })).is_err());

    let menu = ok(
        &mut s,
        "share.customizeMenu",
        json!({ "items": ["publicLink", "email"] }),
    );
    assert_eq!(menu["items"], json!(["publicLink", "email"]));
    let toggled = ok(&mut s, "share.customizeMenu", json!({ "toggle": "email" }));
    assert_eq!(toggled["items"], json!(["publicLink"]));
    let reset = ok(&mut s, "share.customizeMenu", json!({ "reset": true }));
    assert_eq!(reset["reset"], true);

    let gal = ok(
        &mut s,
        "share.gallery",
        json!({ "title": "架构图", "category": "tech" }),
    );
    assert_eq!(gal["submitted"], true);
    let withdrawn = ok(&mut s, "share.gallery", json!({ "action": "withdraw" }));
    assert_eq!(withdrawn["submitted"], false);

    let soc = ok(
        &mut s,
        "share.social",
        json!({ "platform": "x", "message": "新导图" }),
    );
    assert_eq!(soc["shared"], true);
    assert!(run(&mut s, "share.social", json!({ "platform": "unknown" })).is_err());

    let pl = ok(
        &mut s,
        "share.publicLink",
        json!({ "visibility": "private", "password": "secret", "expiresInDays": 7 }),
    );
    assert_eq!(pl["active"], true);
    assert_eq!(pl["passwordProtected"], true);

    let emb = ok(
        &mut s,
        "share.embedLink",
        json!({ "width": 960, "height": 540, "interactive": true }),
    );
    assert!(emb["embedCode"].as_str().unwrap().contains("<iframe"));

    let pub1 = ok(
        &mut s,
        "share.publish",
        json!({ "published": true, "allowEdit": true, "slug": "roadmap" }),
    );
    assert_eq!(pub1["published"], true);
    assert_eq!(pub1["allowEdit"], true);
    assert_eq!(pub1["url"], "xmind://web/roadmap");

    let pub0 = ok(&mut s, "share.publish", json!({ "published": false }));
    assert_eq!(pub0["published"], false);
    assert_eq!(pub0["url"], Value::Null);
    assert!(!s.is_dirty());
}

#[test]
fn share_collaborate_invite_access_and_realtime_multi_session_conflict_sync() {
    let store = TempDir::new("collab-room-p0");
    let store_str = store.0.display().to_string();

    // 1) 所有者 Alice 创建导图并开启持久化协作会话
    let mut alice = Session::blank_seeded(501);
    let r = root(&mut alice, 0);
    ok(
        &mut alice,
        "topic.setTitle",
        json!({ "topic": r, "title": "协作主脑图" }),
    );
    let col = ok(
        &mut alice,
        "share.collaborate",
        json!({
            "actor": "alice@team.dev",
            "cloudId": "room-alpha",
            "emails": ["bob@team.dev"],
            "role": "editor",
            "storeDir": store_str
        }),
    );
    assert_eq!(col["verified"], true);
    assert_eq!(col["revision"], 1);

    // 邀请只读成员 Carol
    let inv_c = ok(
        &mut alice,
        "share.invite",
        json!({
            "cloudId": "room-alpha",
            "email": "carol@team.dev",
            "role": "viewer",
            "message": "欢迎审阅",
            "storeDir": store_str
        }),
    );
    assert_eq!(inv_c["persisted"], true);

    // 2) 独立会话 Bob 查收邀请、未接受前不可写入，接受后可加入拉取真实文档
    let mut bob = Session::blank_seeded(502);
    let bob_inbox = ok(
        &mut bob,
        "share.invite",
        json!({ "action": "list", "email": "bob@team.dev", "storeDir": store_str }),
    );
    assert_eq!(bob_inbox["count"], 1);
    assert_eq!(bob_inbox["invites"][0]["status"], "invited");
    // 未接受邀请前不能推送写操作
    assert!(
        run(
            &mut bob,
            "share.realtime",
            json!({ "action": "push", "cloudId": "room-alpha", "actor": "bob@team.dev", "storeDir": store_str })
        )
        .is_err()
    );
    let bob_acc = ok(
        &mut bob,
        "share.invite",
        json!({ "action": "accept", "cloudId": "room-alpha", "email": "bob@team.dev", "storeDir": store_str }),
    );
    assert_eq!(bob_acc["status"], "accepted");
    let bob_join = ok(
        &mut bob,
        "share.collaborate",
        json!({ "action": "join", "cloudId": "room-alpha", "actor": "bob@team.dev", "storeDir": store_str }),
    );
    assert_eq!(bob_join["verified"], true);
    assert_eq!(bob_join["revision"], 1);

    // 3) 独立会话 Carol（viewer）可加入读取，但严禁写操作或管理权限
    let mut carol = Session::blank_seeded(503);
    ok(
        &mut carol,
        "share.invite",
        json!({ "action": "accept", "cloudId": "room-alpha", "email": "carol@team.dev", "storeDir": store_str }),
    );
    let carol_join = ok(
        &mut carol,
        "share.collaborate",
        json!({ "action": "join", "cloudId": "room-alpha", "actor": "carol@team.dev", "storeDir": store_str }),
    );
    assert_eq!(carol_join["role"], "viewer");
    assert!(
        run(
            &mut carol,
            "share.realtime",
            json!({ "action": "push", "cloudId": "room-alpha", "actor": "carol@team.dev", "storeDir": store_str })
        )
        .is_err()
    );
    assert!(
        run(
            &mut carol,
            "share.manageAccess",
            json!({
                "action": "setRole",
                "cloudId": "room-alpha",
                "actor": "carol@team.dev",
                "email": "bob@team.dev",
                "role": "viewer",
                "storeDir": store_str
            })
        )
        .is_err()
    );

    // 4) 并发编辑不同分支：Alice 推 rev 1->2，Bob 基于 baseRevision=1 推无冲突自动三方合并为 rev 3
    let r_alice = root(&mut alice, 0);
    let _a_branch = add(&mut alice, &r_alice, "Alice后端方案");
    let push_a = ok(
        &mut alice,
        "share.realtime",
        json!({
            "action": "push",
            "cloudId": "room-alpha",
            "actor": "alice@team.dev",
            "baseRevision": 1,
            "storeDir": store_str
        }),
    );
    assert_eq!(push_a["pushed"], true);
    assert_eq!(push_a["revision"], 2);

    let r_bob = root(&mut bob, 0);
    let _b_branch = add(&mut bob, &r_bob, "Bob前端方案");
    let push_b = ok(
        &mut bob,
        "share.realtime",
        json!({
            "action": "push",
            "cloudId": "room-alpha",
            "actor": "bob@team.dev",
            "baseRevision": 1,
            "storeDir": store_str
        }),
    );
    assert_eq!(push_b["pushed"], true);
    assert_eq!(push_b["merged"], true);
    assert_eq!(push_b["conflict"], false);
    assert_eq!(push_b["revision"], 3);

    // Alice 拉取 rev 3，验证双方的分支均被无损合并
    let pull_a = ok(
        &mut alice,
        "share.realtime",
        json!({
            "action": "pull",
            "cloudId": "room-alpha",
            "actor": "alice@team.dev",
            "discardChanges": true,
            "storeDir": store_str
        }),
    );
    assert_eq!(pull_a["revision"], 3);
    assert_eq!(pull_a["topics"], 3);

    // 5) 并发修改同一主题：Alice 改根标题推 rev 4，Bob 基于 rev 3 改同根标题推送触发真实冲突拦截
    let r_a2 = root(&mut alice, 0);
    ok(
        &mut alice,
        "topic.setTitle",
        json!({ "topic": r_a2, "title": "Alice终版标题" }),
    );
    let push_a2 = ok(
        &mut alice,
        "share.realtime",
        json!({
            "action": "push",
            "cloudId": "room-alpha",
            "actor": "alice@team.dev",
            "baseRevision": 3,
            "storeDir": store_str
        }),
    );
    assert_eq!(push_a2["revision"], 4);

    let r_b2 = root(&mut bob, 0);
    ok(
        &mut bob,
        "topic.setTitle",
        json!({ "topic": r_b2, "title": "Bob冲突标题" }),
    );
    let conflict = ok(
        &mut bob,
        "share.realtime",
        json!({
            "action": "push",
            "cloudId": "room-alpha",
            "actor": "bob@team.dev",
            "baseRevision": 3,
            "storeDir": store_str
        }),
    );
    assert_eq!(conflict["pushed"], false);
    assert_eq!(conflict["conflict"], true);
    assert!(
        conflict["conflictingTopics"]
            .as_array()
            .unwrap()
            .contains(&json!(r_b2))
    );

    // 6) 光标心跳同步 + 移除成员后实时撤销读写权限
    let cur = ok(
        &mut alice,
        "share.realtime",
        json!({
            "action": "cursor",
            "cloudId": "room-alpha",
            "actor": "alice@team.dev",
            "topic": r_a2,
            "storeDir": store_str
        }),
    );
    assert_eq!(cur["onlineCount"], 1);

    ok(
        &mut alice,
        "share.manageAccess",
        json!({
            "action": "remove",
            "cloudId": "room-alpha",
            "actor": "alice@team.dev",
            "email": "bob@team.dev",
            "storeDir": store_str
        }),
    );
    let check_bob = ok(
        &mut alice,
        "share.manageAccess",
        json!({
            "action": "check",
            "cloudId": "room-alpha",
            "email": "bob@team.dev",
            "permission": "read",
            "storeDir": store_str
        }),
    );
    assert_eq!(check_bob["allowed"], false);
    assert!(
        run(
            &mut bob,
            "share.realtime",
            json!({
                "action": "pull",
                "cloudId": "room-alpha",
                "actor": "bob@team.dev",
                "discardChanges": true,
                "storeDir": store_str
            })
        )
        .is_err()
    );
}

#[test]
fn share_email_public_link_and_publish_produce_real_artifacts_and_enforce_revocation() {
    let store = TempDir::new("share-artifacts-p0");
    let out_dir = TempDir::new("share-out-p0");
    let store_str = store.0.display().to_string();

    let mut s = Session::blank_seeded(511);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "季度发布路线" }),
    );
    add(&mut s, &r, "核心交付物");

    // 1) share.email 生成真实 PDF / PNG 附件及标准 RFC-5322 MIME .eml 草稿
    let pdf_att = out_dir.path("q1.pdf");
    let pdf_eml = out_dir.path("q1.eml");
    let em_pdf = ok(
        &mut s,
        "share.email",
        json!({
            "to": "boss@corp.dev",
            "subject": "季度发布",
            "body": "请审阅附件 PDF",
            "format": "pdf",
            "attachmentPath": pdf_att,
            "emlPath": pdf_eml,
            "storeDir": store_str
        }),
    );
    assert_eq!(em_pdf["verified"], true);
    let pdf_bytes = std::fs::read(&pdf_att).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"), "附件必须是真实 PDF");
    let eml_text = std::fs::read_to_string(&pdf_eml).unwrap();
    assert!(eml_text.contains("MIME-Version: 1.0"));
    assert!(eml_text.contains("multipart/mixed"));
    assert!(eml_text.contains("Content-Type: application/pdf"));
    assert!(eml_text.contains("Content-Transfer-Encoding: base64"));

    let png_att = out_dir.path("q1.png");
    let em_png = ok(
        &mut s,
        "share.email",
        json!({
            "to": "boss@corp.dev",
            "format": "png",
            "attachmentPath": png_att,
            "storeDir": store_str
        }),
    );
    assert_eq!(em_png["verified"], true);
    assert!(
        std::fs::read(&png_att)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );

    // 2) share.publicLink 强制执行密码哈希、过期时间、禁止下载与吊销
    let pl = ok(
        &mut s,
        "share.publicLink",
        json!({
            "visibility": "private",
            "password": "vault-password-99",
            "allowDownload": false,
            "expiresInDays": 1,
            "storeDir": store_str
        }),
    );
    let token = pl["token"].as_str().unwrap().to_string();
    let expires_at = pl["expiresAtMs"].as_u64().unwrap();

    // 独立访客会话校验各种拒绝场景
    let mut visitor = Session::blank_seeded(512);
    assert!(
        run(
            &mut visitor,
            "share.publicLink",
            json!({ "action": "resolve", "token": token, "storeDir": store_str })
        )
        .is_err()
    );
    assert!(
        run(
            &mut visitor,
            "share.publicLink",
            json!({ "action": "resolve", "token": token, "password": "wrong", "storeDir": store_str })
        )
        .is_err()
    );
    // 过期后必须拒绝
    assert!(
        run(
            &mut visitor,
            "share.publicLink",
            json!({
                "action": "resolve",
                "token": token,
                "password": "vault-password-99",
                "nowMs": expires_at + 1000,
                "storeDir": store_str
            })
        )
        .is_err()
    );
    // allowDownload=false 时尝试下载必须拒绝
    let forbidden_dl = out_dir.path("forbidden.xmind");
    assert!(
        run(
            &mut visitor,
            "share.publicLink",
            json!({
                "action": "resolve",
                "token": token,
                "password": "vault-password-99",
                "downloadPath": forbidden_dl,
                "storeDir": store_str
            })
        )
        .is_err()
    );
    // 正确密码只读访问通过并核验包内容
    let ok_visit = ok(
        &mut visitor,
        "share.publicLink",
        json!({
            "action": "resolve",
            "token": token,
            "password": "vault-password-99",
            "storeDir": store_str
        }),
    );
    assert_eq!(ok_visit["accessible"], true);
    assert_eq!(ok_visit["topics"], 2);

    // 关闭链接吊销后不可访问
    ok(
        &mut s,
        "share.publicLink",
        json!({ "visibility": "off", "storeDir": store_str }),
    );
    assert!(
        run(
            &mut visitor,
            "share.publicLink",
            json!({
                "action": "resolve",
                "token": token,
                "password": "vault-password-99",
                "storeDir": store_str
            })
        )
        .is_err()
    );

    // 3) share.publish 生成真实静态 HTML+SVG 与 .xmind 快照，取消发布物理删除并拒绝访问
    let published = ok(
        &mut s,
        "share.publish",
        json!({
            "published": true,
            "allowEdit": true,
            "allowComment": false,
            "slug": "q1-roadmap",
            "storeDir": store_str
        }),
    );
    assert_eq!(published["verified"], true);
    let html_path = std::path::PathBuf::from(published["htmlPath"].as_str().unwrap());
    let snap_path = std::path::PathBuf::from(published["snapshotPath"].as_str().unwrap());
    assert!(html_path.exists());
    assert!(snap_path.exists());
    let html = std::fs::read_to_string(&html_path).unwrap();
    assert!(html.contains("<svg"));
    assert!(html.contains("data-allow-edit=\"true\""));
    assert_eq!(Session::open(&snap_path).unwrap().doc().live_count(), 2);

    let fetched = ok(
        &mut visitor,
        "share.publish",
        json!({ "action": "fetch", "slug": "q1-roadmap", "storeDir": store_str }),
    );
    assert_eq!(fetched["containsSvg"], true);
    assert_eq!(fetched["allowEdit"], true);

    let unpublished = ok(
        &mut s,
        "share.publish",
        json!({ "published": false, "slug": "q1-roadmap", "storeDir": store_str }),
    );
    assert_eq!(unpublished["revoked"], true);
    assert!(!html_path.exists());
    assert!(!snap_path.exists());
    assert!(
        run(
            &mut visitor,
            "share.publish",
            json!({ "action": "fetch", "slug": "q1-roadmap", "storeDir": store_str })
        )
        .is_err()
    );
}
