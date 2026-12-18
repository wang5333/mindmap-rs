use super::*;

#[test]
fn app_rate_us_and_print_settings() {
    let mut s = Session::blank_seeded(121);

    let rated = ok(
        &mut s,
        "app.rateUs",
        json!({ "rating": 5, "comment": "非常流畅" }),
    );
    assert_eq!(rated["submitted"], true);
    assert_eq!(rated["rating"], 5);
    assert!(run(&mut s, "app.rateUs", json!({ "rating": 6 })).is_err());

    let pr = ok(
        &mut s,
        "print.printer",
        json!({ "printer": "Office Laser", "copies": 3, "duplex": "longEdge" }),
    );
    assert_eq!(pr["printer"], "Office Laser");
    assert_eq!(pr["copies"], 3);
    assert_eq!(pr["duplex"], "longEdge");
    assert!(run(&mut s, "print.printer", json!({ "copies": 0 })).is_err());

    let ps = ok(
        &mut s,
        "print.pageSize",
        json!({ "size": "A3", "orientation": "portrait", "margins": "narrow" }),
    );
    assert_eq!(ps["size"], "A3");
    assert_eq!(ps["orientation"], "portrait");
    assert_eq!(ps["margins"], "narrow");
    assert!(run(&mut s, "print.pageSize", json!({ "size": "A0" })).is_err());

    let sc = ok(
        &mut s,
        "print.scale",
        json!({ "mode": "custom", "percent": 125 }),
    );
    assert_eq!(sc["mode"], "custom");
    assert_eq!(sc["percent"], 125);
    assert!(run(&mut s, "print.scale", json!({ "mode": "custom" })).is_err());

    let sp = ok(&mut s, "print.split", json!({ "columns": 2, "rows": 3 }));
    assert_eq!(sp["enabled"], true);
    assert_eq!(sp["totalPages"], 6);
    assert!(run(&mut s, "print.split", json!({ "columns": 0 })).is_err());

    assert_eq!(
        ok(&mut s, "print.background", json!({ "enabled": false }))["enabled"],
        false
    );
    assert_eq!(ok(&mut s, "print.background", json!({}))["enabled"], true);

    assert_eq!(
        ok(&mut s, "print.monochrome", json!({ "enabled": true }))["enabled"],
        true
    );
    assert_eq!(ok(&mut s, "print.monochrome", json!({}))["enabled"], false);
    assert!(!s.is_dirty());
}

#[test]
fn print_map_branch_and_zone_spool_to_pdf() {
    let dir = TempDir::new("print-ext");
    let mut s = Session::blank_seeded(122);
    let r = root(&mut s, 0);
    let b1 = add(&mut s, &r, "产品规划");
    add(&mut s, &b1, "里程碑 A");
    let b2 = add(&mut s, &r, "研发实施");
    ok(&mut s, "sheet.add", json!({ "title": "画布 2" }));
    ok(&mut s, "print.split", json!({ "columns": 2, "rows": 2 }));

    let map_pdf = dir.path("map.pdf");
    let pm = ok(
        &mut s,
        "print.map",
        json!({ "scope": "all", "path": map_pdf }),
    );
    assert_eq!(pm["sheets"], 2);
    assert_eq!(pm["pagesPerCopy"], 8);
    assert!(std::fs::read(&map_pdf).unwrap().starts_with(b"%PDF-"));

    let branch_pdf = dir.path("branch.pdf");
    let pb = ok(
        &mut s,
        "print.branch",
        json!({ "topic": b1, "path": branch_pdf }),
    );
    assert_eq!(pb["topics"], 2);
    assert_eq!(pb["pagesPerCopy"], 4);
    assert!(std::fs::read(&branch_pdf).unwrap().starts_with(b"%PDF-"));

    let z = ok(
        &mut s,
        "zone.create",
        json!({ "title": "核心专区", "items": [b1, b2] }),
    );
    let zone_id = z["id"].as_str().unwrap().to_string();
    let zone_pdf = dir.path("zone.pdf");
    let pz = ok(
        &mut s,
        "print.zone",
        json!({ "zone": zone_id, "path": zone_pdf }),
    );
    assert_eq!(pz["title"], "核心专区");
    assert_eq!(pz["items"], 2);
    assert!(std::fs::read(&zone_pdf).unwrap().starts_with(b"%PDF-"));
    assert!(run(&mut s, "print.zone", json!({ "zone": "missing" })).is_err());
}
