use super::*;

#[test]
fn ai_illustration_and_remove_background_with_undo_redo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let ill = ok(
        &mut s,
        "ai.illustration",
        json!({ "topic": r, "style": "3d", "prompt": "火箭发射", "width": 320, "height": 240 }),
    );
    assert_eq!(ill["style"], "3d");
    assert_eq!(field(&s, &r, "image").unwrap()["aiGenerated"], true);

    let rm = ok(&mut s, "ai.removeImageBackground", json!({ "topic": r }));
    assert_eq!(rm["backgroundRemoved"], true);
    assert_eq!(field(&s, &r, "image").unwrap()["backgroundRemoved"], true);

    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &r, "image")
            .unwrap()
            .get("backgroundRemoved")
            .is_none()
    );

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(field(&s, &r, "image").unwrap()["backgroundRemoved"], true);

    assert!(
        run(
            &mut s,
            "ai.illustration",
            json!({ "topic": r, "style": "invalid" })
        )
        .is_err()
    );

    let c = add(&mut s, &r, "无图节点");
    assert!(run(&mut s, "ai.removeImageBackground", json!({ "topic": c })).is_err());
}

#[test]
fn ai_credits_map_refine_and_reorganize() {
    let mut s = Session::blank();
    let st = ok(&mut s, "ai.credits", json!({}));
    assert_eq!(st["balance"], 100);
    let bought = ok(
        &mut s,
        "ai.credits",
        json!({ "action": "purchase", "amount": 500 }),
    );
    assert_eq!(bought["balance"], 600);
    let used = ok(
        &mut s,
        "ai.credits",
        json!({ "action": "consume", "amount": 50 }),
    );
    assert_eq!(used["balance"], 550);
    assert!(
        run(
            &mut s,
            "ai.credits",
            json!({ "action": "consume", "amount": 9999 })
        )
        .is_err()
    );

    let r = root(&mut s, 0);
    add(&mut s, &r, "  Gamma   Topic  ");
    add(&mut s, &r, "Alpha");
    add(&mut s, &r, "Beta");

    let ref_res = ok(&mut s, "ai.mapRefine", json!({}));
    assert_eq!(ref_res["refinedCount"], 1);

    let reorg = ok(
        &mut s,
        "ai.reorganize",
        json!({ "topic": r, "strategy": "alphabetical" }),
    );
    assert_eq!(reorg["childCount"], 3);
    let outline = ok(&mut s, "doc.outline", json!({}));
    assert_eq!(outline[1]["title"], "Alpha");
    assert_eq!(outline[2]["title"], "Beta");
    assert_eq!(outline[3]["title"], "Gamma Topic");

    ok(&mut s, "edit.undo", json!({}));
    let outline_after_undo = ok(&mut s, "doc.outline", json!({}));
    assert_eq!(outline_after_undo[1]["title"], "Gamma Topic");
}

#[test]
fn ai_thinking_mcp_cli_and_account_signin_signout() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = ok(
        &mut s,
        "ai.thinking",
        json!({ "action": "toggle", "enabled": true }),
    );
    assert_eq!(t1["open"], true);
    let t2 = ok(
        &mut s,
        "ai.thinking",
        json!({ "action": "addToNote", "topic": r, "content": "思考链路记录" }),
    );
    assert_eq!(t2["addedToNote"], true);
    assert!(field(&s, &r, "notes").is_some());
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &r, "notes").is_none());

    let mcp = ok(
        &mut s,
        "ai.mcp",
        json!({ "enabled": true, "transport": "sse", "port": 39000 }),
    );
    assert_eq!(mcp["enabled"], true);
    assert_eq!(mcp["transport"], "sse");
    assert!(run(&mut s, "ai.mcp", json!({ "port": 80 })).is_err());

    let cli = ok(&mut s, "ai.cli", json!({ "action": "install" }));
    assert_eq!(cli["installed"], true);
    let cli_off = ok(&mut s, "ai.cli", json!({ "action": "uninstall" }));
    assert_eq!(cli_off["installed"], false);

    let signed_in = ok(
        &mut s,
        "account.signIn",
        json!({ "method": "email", "email": "user@example.com", "name": "测试用户" }),
    );
    assert_eq!(signed_in["signedIn"], true);
    assert_eq!(signed_in["name"], "测试用户");

    let signed_out = ok(&mut s, "account.signOut", json!({}));
    assert_eq!(signed_out["signedIn"], false);
    assert_eq!(signed_out["wasSignedIn"], true);

    assert!(
        run(
            &mut s,
            "account.signIn",
            json!({ "method": "email", "email": "bad-email" })
        )
        .is_err()
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for (cmd, args) in [
        ("ai.illustration", json!({ "topic": "x" })),
        ("ai.mapRefine", json!({})),
        ("ai.reorganize", json!({})),
        ("ai.removeImageBackground", json!({ "topic": "x" })),
        ("ai.thinking", json!({})),
    ] {
        assert_eq!(
            run(&mut ro, cmd, args).unwrap_err().code(),
            "read-only",
            "{cmd}"
        );
    }
}
