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
