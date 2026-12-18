use super::*;

#[test]
fn account_profile_gift_card_and_coupon() {
    let mut s = Session::blank();
    let prof0 = ok(&mut s, "account.profile", json!({}));
    assert_eq!(prof0["signedIn"], false);
    assert!(run(&mut s, "account.profile", json!({ "name": "未登录修改" })).is_err());

    ok(
        &mut s,
        "account.signIn",
        json!({ "method": "email", "email": "member@example.com", "name": "旧名字" }),
    );
    let prof1 = ok(
        &mut s,
        "account.profile",
        json!({ "name": "新名字", "avatar": "xmind://avatars/1.png" }),
    );
    assert_eq!(prof1["signedIn"], true);
    assert_eq!(prof1["name"], "新名字");

    let gc = ok(
        &mut s,
        "account.giftCard",
        json!({ "code": "XMIND-YEAR-2026" }),
    );
    assert_eq!(gc["redeemed"], true);
    assert_eq!(gc["addedMonths"], 12);
    assert_eq!(gc["plan"], "pro");
    assert!(
        run(
            &mut s,
            "account.giftCard",
            json!({ "code": "XMIND-YEAR-2026" })
        )
        .is_err()
    );
    assert!(run(&mut s, "account.giftCard", json!({ "code": "short" })).is_err());

    let cp = ok(&mut s, "account.coupon", json!({ "code": "SAVE30" }));
    assert_eq!(cp["coupon"]["discountPercent"], 30);
    let list = ok(&mut s, "account.coupon", json!({ "action": "list" }));
    assert_eq!(list["activeCoupon"]["code"], "SAVE30");
    let cleared = ok(&mut s, "account.coupon", json!({ "action": "clear" }));
    assert_eq!(cleared["activeCoupon"], Value::Null);
}

#[test]
fn help_news_guide_feedback_whats_new_and_discord() {
    let mut s = Session::blank();
    let n1 = ok(&mut s, "help.news", json!({}));
    assert_eq!(n1["unreadCount"], 1);
    let n2 = ok(&mut s, "help.news", json!({ "markRead": true }));
    assert_eq!(n2["unreadCount"], 0);

    let guide = ok(&mut s, "help.userGuide", json!({ "topic": "cloud" }));
    assert_eq!(guide["count"], 1);
    let all_guide = ok(&mut s, "help.userGuide", json!({}));
    assert_eq!(all_guide["count"], 5);

    let fb = ok(
        &mut s,
        "help.feedback",
        json!({
            "category": "feature",
            "message": "希望增加更多快捷键",
            "includeDiagnostics": true
        }),
    );
    assert_eq!(fb["ticketId"], "fb-1");
    assert!(fb["diagnostics"]["version"].is_string());
    assert!(run(&mut s, "help.feedback", json!({ "message": "   " })).is_err());

    let wn = ok(&mut s, "help.whatsNew", json!({}));
    assert_eq!(wn["version"], env!("CARGO_PKG_VERSION"));
    assert!(!wn["highlights"].as_array().unwrap().is_empty());

    let dc = ok(&mut s, "help.discord", json!({}));
    assert_eq!(dc["community"], "Xmind Discord");
    assert!(!s.is_dirty());
}

#[test]
fn account_signin_real_credential_auth_and_feedback_draft_vs_http_delivery() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let store = TempDir::new("acct-fb-p0");
    let store_str = store.0.display().to_string();

    // 1) account.signIn：注册加盐哈希凭据、不落明文密码、错密拒绝、跨会话真实验证
    let mut s = Session::blank_seeded(611);
    assert!(
        run(
            &mut s,
            "account.signIn",
            json!({ "method": "email", "email": "dev@open.org", "requireVerified": true })
        )
        .is_err()
    );
    let reg = ok(
        &mut s,
        "account.signIn",
        json!({
            "action": "register",
            "method": "email",
            "email": "dev@open.org",
            "password": "my-strong-password-99",
            "name": "开源开发者",
            "storeDir": store_str
        }),
    );
    assert_eq!(reg["verified"], true);
    assert_eq!(reg["authMode"], "local_credential");
    assert!(reg["sessionToken"].is_string());

    // 磁盘 accounts.json 不得包含明文密码
    let db_text = std::fs::read_to_string(store.0.join("accounts.json")).unwrap();
    assert!(!db_text.contains("my-strong-password-99"));

    // 跨新会话：错密码必须拒绝，对密码通过
    let mut peer = Session::blank_seeded(612);
    assert!(
        run(
            &mut peer,
            "account.signIn",
            json!({
                "email": "dev@open.org",
                "password": "wrong-password",
                "storeDir": store_str
            })
        )
        .is_err()
    );
    let logged = ok(
        &mut peer,
        "account.signIn",
        json!({
            "email": "dev@open.org",
            "password": "my-strong-password-99",
            "storeDir": store_str
        }),
    );
    assert_eq!(logged["verified"], true);
    assert_eq!(logged["name"], "开源开发者");

    // 2) help.feedback：草稿落盘、待确认拦截、真实 HTTP 送达
    let draft_file = store.path("fb-draft.json");
    let draft = ok(
        &mut peer,
        "help.feedback",
        json!({
            "category": "bug",
            "message": "离线诊断草稿测试",
            "outputPath": draft_file,
            "storeDir": store_str
        }),
    );
    assert_eq!(draft["deliveryStatus"], "draft_saved");
    assert_eq!(draft["delivered"], false);
    assert!(std::path::Path::new(&draft_file).exists());
    let draft_json: Value =
        serde_json::from_str(&std::fs::read_to_string(&draft_file).unwrap()).unwrap();
    assert_eq!(draft_json["diagnostics"]["sanitized"], true);

    // 配置了 endpoint 但未 confirmSend=true，绝不擅自发送
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let ep = format!("http://{addr}");
    let await_confirm = ok(
        &mut peer,
        "help.feedback",
        json!({
            "category": "feature",
            "message": "待用户确认后再发",
            "endpoint": ep,
            "confirmSend": false,
            "storeDir": store_str
        }),
    );
    assert_eq!(await_confirm["deliveryStatus"], "awaiting_confirmation");
    assert_eq!(await_confirm["needsConfirmation"], true);
    assert_eq!(await_confirm["delivered"], false);

    let srv = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = br#"{"accepted":true,"ticketId":"remote-77"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });

    let delivered = ok(
        &mut peer,
        "help.feedback",
        json!({
            "category": "bug",
            "message": "用户已确认发送的反馈",
            "endpoint": ep,
            "confirmSend": true,
            "storeDir": store_str
        }),
    );
    assert_eq!(delivered["deliveryStatus"], "delivered");
    assert_eq!(delivered["delivered"], true);
    assert_eq!(delivered["remoteTicketId"], "remote-77");
    let _ = srv.join();
}
