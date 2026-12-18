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
