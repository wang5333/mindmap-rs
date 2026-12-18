use super::*;

#[test]
fn app_upgrade_license_subscription_and_updates() {
    let mut s = Session::blank_seeded(111);

    let sub0 = ok(&mut s, "app.subscriptionInfo", json!({}));
    assert_eq!(sub0["plan"], "free");
    assert_eq!(sub0["status"], "free");

    let lic0 = ok(&mut s, "app.licenseInfo", json!({}));
    assert_eq!(lic0["activated"], false);
    assert_eq!(lic0["plan"], "free");

    let upg = ok(
        &mut s,
        "app.upgrade",
        json!({ "plan": "proPlus", "billing": "yearly" }),
    );
    assert_eq!(upg["open"], true);
    assert_eq!(upg["selectedPlan"], "proPlus");
    assert!(run(&mut s, "app.upgrade", json!({ "plan": "unknown" })).is_err());

    assert!(run(&mut s, "app.enterLicense", json!({ "key": "short" })).is_err());
    assert!(
        run(
            &mut s,
            "app.enterLicense",
            json!({ "key": "XM-1234-5678", "plan": "free" })
        )
        .is_err()
    );

    let entered = ok(
        &mut s,
        "app.enterLicense",
        json!({ "key": "XM-2026-ABCD-9999", "plan": "proPlus", "holder": "Alice" }),
    );
    assert_eq!(entered["active"], true);
    assert_eq!(entered["plan"], "proPlus");
    assert_eq!(entered["maskedKey"], "XM-2****9999");

    let sub1 = ok(&mut s, "app.subscriptionInfo", json!({}));
    assert_eq!(sub1["plan"], "proPlus");
    assert_eq!(sub1["status"], "active");

    let lic1 = ok(&mut s, "app.licenseInfo", json!({}));
    assert_eq!(lic1["activated"], true);
    assert_eq!(lic1["holder"], "Alice");

    let removed = ok(&mut s, "app.enterLicense", json!({ "remove": true }));
    assert_eq!(removed["active"], false);
    assert_eq!(ok(&mut s, "app.licenseInfo", json!({}))["activated"], false);

    let upd = ok(&mut s, "app.checkForUpdates", json!({ "channel": "beta" }));
    assert_eq!(upd["checked"], true);
    assert_eq!(upd["channel"], "beta");
    assert_eq!(upd["updateAvailable"], false);
    assert!(
        run(
            &mut s,
            "app.checkForUpdates",
            json!({ "channel": "nightly" })
        )
        .is_err()
    );
    assert!(!s.is_dirty());
}

#[test]
fn app_visibility_quit_keep_windows_and_close_all_windows() {
    let mut s = Session::blank_seeded(112);

    let h = ok(&mut s, "app.hide", json!({}));
    assert_eq!(h["hidden"], true);

    let ho = ok(&mut s, "app.hideOthers", json!({}));
    assert_eq!(ho["othersHidden"], true);

    ok(&mut s, "window.minimize", json!({}));
    let shown = ok(&mut s, "app.showAll", json!({}));
    assert_eq!(shown["hidden"], false);
    assert_eq!(shown["othersHidden"], false);
    assert_eq!(shown["minimized"], false);

    ok(&mut s, "file.newTab", json!({}));
    let r = root(&mut s, 0);
    add(&mut s, &r, "未保存节点");

    let qk = ok(&mut s, "app.quitKeepWindows", json!({}));
    assert_eq!(qk["keepWindows"], true);
    assert_eq!(qk["openTabs"], 2);
    assert_eq!(qk["needsConfirmation"], true);

    let blocked = ok(&mut s, "app.closeAllWindows", json!({}));
    assert_eq!(blocked["closed"], false);
    assert_eq!(blocked["needsConfirmation"], true);
    assert_eq!(blocked["dirtyTabs"], 1);
    assert_eq!(s.tabs().count(), 2);

    let closed = ok(
        &mut s,
        "app.closeAllWindows",
        json!({ "discardChanges": true }),
    );
    assert_eq!(closed["closed"], true);
    assert_eq!(closed["closedCount"], 2);
    assert_eq!(s.tabs().count(), 1);
    assert!(!s.is_dirty());
}

#[test]
fn license_hmac_verification_and_http_endpoint_reject_forged_keys() {
    let mut s = Session::blank_seeded(601);

    // 1) 非签名旧格式在 requireVerified=true 时拒绝，不传时诚实标 verified=false
    assert!(
        run(
            &mut s,
            "app.enterLicense",
            json!({ "key": "XM-FAKE-1234-5678", "plan": "pro", "requireVerified": true })
        )
        .is_err()
    );
    let legacy = ok(
        &mut s,
        "app.enterLicense",
        json!({ "key": "XM-FAKE-1234-5678", "plan": "pro" }),
    );
    assert_eq!(legacy["verified"], false);
    assert_eq!(legacy["verificationMode"], "unverified_legacy_key");

    // 2) 独立可验证 HMAC-SHA256 签名序列号
    let payload = "MM-PRO-20260001";
    let tag = mm_format_xmind::hmac_sha256_hex(b"mindmap-rs-open-license-v1", payload.as_bytes())
        [..16]
        .to_ascii_uppercase();
    let valid_key = format!("{payload}-{tag}");

    let verified = ok(
        &mut s,
        "app.enterLicense",
        json!({ "key": valid_key, "plan": "pro", "holder": "开源用户", "requireVerified": true }),
    );
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["verificationMode"], "hmac-sha256");
    assert_eq!(ok(&mut s, "app.licenseInfo", json!({}))["verified"], true);

    // 篡改签名 1 个字符或更换 plan 均必须拒绝
    let tampered = format!("{payload}-0000000000000000");
    assert!(
        run(
            &mut s,
            "app.enterLicense",
            json!({ "key": tampered, "plan": "pro" })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "app.enterLicense",
            json!({ "key": valid_key, "plan": "team" })
        )
        .is_err()
    );
}
