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
