use crate::*;

fn zones_of(s: &Session, sheet: usize) -> Vec<Value> {
    sheet_field(s, sheet, "zones")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

#[test]
fn zone_create_from_selection_and_undo_redo() {
    let mut s = Session::blank_seeded(201);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");

    let created = ok(
        &mut s,
        "zone.create",
        json!({ "title": "基础专区", "x": 10, "y": 20, "width": 400, "height": 250 }),
    );
    let zid = created["id"].as_str().unwrap().to_string();
    assert_eq!(zones_of(&s, 0).len(), 1);
    assert_eq!(zones_of(&s, 0)[0]["title"], "基础专区");
    assert_eq!(
        zones_of(&s, 0)[0]["size"],
        json!({ "width": 400.0, "height": 250.0 })
    );

    let sel = ok(
        &mut s,
        "zone.fromSelection",
        json!({ "topic": [a, b], "title": "选区专区" }),
    );
    assert_eq!(zones_of(&s, 0).len(), 2);
    assert_eq!(sel["zone"]["items"], json!([a, b]));
    assert_eq!(sel["zone"]["autoFitContent"], true);

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(zones_of(&s, 0).len(), 1);
    assert_eq!(zones_of(&s, 0)[0]["id"], zid);

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(zones_of(&s, 0).len(), 2);
}

#[test]
fn zone_edit_title_protects_rich_text_and_unknown_fields() {
    let mut s = from_content(
        r##"[{"id":"s","class":"sheet","title":"画布","rootTopic":{"id":"r","title":"中心"},"zones":[{"id":"z1","title":"旧名","style":{"id":"st1","properties":{"svg:fill":"#EEEEEE"}},"customFlag":99},{"id":"z2","title":"富","attributedTitle":[{"text":"富"}]}]}]"##,
    );

    let r1 = ok(
        &mut s,
        "zone.editTitle",
        json!({ "zone": "z1", "title": "新名" }),
    );
    assert_eq!(r1["changed"], true);
    assert_eq!(zones_of(&s, 0)[0]["title"], "新名");
    assert_eq!(zones_of(&s, 0)[0]["customFlag"], 99);
    assert_eq!(zones_of(&s, 0)[0]["style"]["id"], "st1");

    // 幂等
    assert_eq!(
        ok(
            &mut s,
            "zone.editTitle",
            json!({ "zone": "z1", "title": "新名" })
        )["changed"],
        false
    );

    // 富文本拒绝覆盖
    assert!(
        run(
            &mut s,
            "zone.editTitle",
            json!({ "zone": "z2", "title": "覆盖" })
        )
        .is_err()
    );
    assert_eq!(zones_of(&s, 0)[1]["title"], "富");
}

#[test]
fn zone_resize_with_and_without_lock_ratio() {
    let mut s = Session::blank_seeded(202);
    let z = ok(
        &mut s,
        "zone.create",
        json!({ "width": 200, "height": 100, "lockRatio": true }),
    );
    let zid = z["id"].as_str().unwrap().to_string();

    // 锁定纵横比时仅改宽，高按比例缩放 200:100 -> 400:200
    let r1 = ok(&mut s, "zone.resize", json!({ "zone": zid, "width": 400 }));
    assert_eq!(r1["changed"], true);
    assert_eq!(
        zones_of(&s, 0)[0]["size"],
        json!({ "width": 400.0, "height": 200.0 })
    );

    // 解除锁定后单独改高
    ok(
        &mut s,
        "zone.resize",
        json!({ "zone": zid, "height": 300, "lockRatio": false }),
    );
    assert_eq!(
        zones_of(&s, 0)[0]["size"],
        json!({ "width": 400.0, "height": 300.0 })
    );

    // 非法宽高与空参数拒绝
    assert!(run(&mut s, "zone.resize", json!({ "zone": zid })).is_err());
    assert!(run(&mut s, "zone.resize", json!({ "zone": zid, "width": 0 })).is_err());
    assert!(run(&mut s, "zone.resize", json!({ "zone": zid, "height": -10 })).is_err());
}

#[test]
fn zone_auto_fit_fold_unfold_idempotent() {
    let mut s = Session::blank_seeded(203);
    let zid = ok(&mut s, "zone.create", json!({}))["id"]
        .as_str()
        .unwrap()
        .to_string();

    assert_eq!(
        ok(
            &mut s,
            "zone.autoFit",
            json!({ "zone": zid, "enabled": true, "width": 360, "height": 180 })
        )["changed"],
        true
    );
    assert_eq!(
        ok(
            &mut s,
            "zone.autoFit",
            json!({ "zone": zid, "enabled": true, "width": 360, "height": 180 })
        )["changed"],
        false
    );
    assert!(run(&mut s, "zone.autoFit", json!({ "zone": zid, "width": 300 })).is_err());

    assert_eq!(
        ok(&mut s, "zone.fold", json!({ "zone": zid }))["changed"],
        true
    );
    assert_eq!(zones_of(&s, 0)[0]["folded"], true);
    assert_eq!(
        ok(&mut s, "zone.fold", json!({ "zone": zid }))["changed"],
        false
    );

    assert_eq!(
        ok(&mut s, "zone.unfold", json!({ "zone": zid }))["changed"],
        true
    );
    assert_eq!(zones_of(&s, 0)[0]["folded"], false);
    assert_eq!(
        ok(&mut s, "zone.unfold", json!({ "zone": zid }))["changed"],
        false
    );
}

#[test]
fn zone_duplicate_clear_content_and_delete_only_keep_topics() {
    let mut s = Session::blank_seeded(204);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "保留主题");

    let zid = ok(
        &mut s,
        "zone.fromSelection",
        json!({ "topic": a, "x": 100, "y": 50 }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    // duplicate 默认不复制 items 且偏移 (+24, +24)
    let dup = ok(&mut s, "zone.duplicate", json!({ "zone": zid }));
    let dup_id = dup["id"].as_str().unwrap().to_string();
    assert_ne!(dup_id, zid);
    assert_eq!(dup["zone"]["position"], json!({ "x": 124.0, "y": 74.0 }));
    assert_eq!(dup["zone"]["items"], json!([]));

    // clearContent 仅清空 items，不删主题
    let cleared = ok(&mut s, "zone.clearContent", json!({ "zone": zid }));
    assert_eq!(cleared["changed"], true);
    assert_eq!(zones_of(&s, 0)[0]["items"], json!([]));
    assert_eq!(
        ok(&mut s, "zone.clearContent", json!({ "zone": zid }))["changed"],
        false
    );
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": a }))["title"],
        "保留主题"
    );

    // deleteOnly 移除两个专区后 zones 字段被清理，主题仍存在
    ok(&mut s, "zone.deleteOnly", json!({ "zone": dup_id }));
    ok(&mut s, "zone.deleteOnly", json!({ "zone": zid }));
    assert!(sheet_field(&s, 0, "zones").is_none());
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": a }))["title"],
        "保留主题"
    );

    // 撤销恢复被删专区
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(zones_of(&s, 0).len(), 1);
}

#[test]
fn zone_create_by_drag_normalizes_rect_and_rejects_zero_area() {
    let mut s = Session::blank_seeded(205);
    let created = ok(
        &mut s,
        "zone.createByDrag",
        json!({ "x1": 300, "y1": 250, "x2": 100, "y2": 50, "title": "拖拽专区" }),
    );
    assert_eq!(created["zone"]["title"], "拖拽专区");
    assert_eq!(
        created["zone"]["position"],
        json!({ "x": 100.0, "y": 50.0 })
    );
    assert_eq!(
        created["zone"]["size"],
        json!({ "width": 200.0, "height": 200.0 })
    );

    assert!(
        run(
            &mut s,
            "zone.createByDrag",
            json!({ "x1": 10, "y1": 20, "x2": 10, "y2": 80 })
        )
        .is_err()
    );

    ok(&mut s, "edit.undo", json!({}));
    assert!(zones_of(&s, 0).is_empty());
}

#[test]
fn zone_resize_to_fit_tracks_member_topics_and_is_idempotent() {
    let mut s = Session::blank_seeded(206);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "主题甲");
    let b = add(&mut s, &r, "主题乙");

    let zid = ok(
        &mut s,
        "zone.fromSelection",
        json!({ "topic": [a, b], "x": 0, "y": 0, "width": 10, "height": 10 }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    let fitted = ok(
        &mut s,
        "zone.resizeToFit",
        json!({ "zone": zid, "padding": 20 }),
    );
    assert_eq!(fitted["changed"], true);
    assert!(fitted["zone"]["size"]["width"].as_f64().unwrap() > 40.0);
    assert!(fitted["zone"]["size"]["height"].as_f64().unwrap() > 40.0);

    // 幂等
    assert_eq!(
        ok(
            &mut s,
            "zone.resizeToFit",
            json!({ "zone": zid, "padding": 20 })
        )["changed"],
        false
    );

    // 非法 padding 拒绝
    assert!(
        run(
            &mut s,
            "zone.resizeToFit",
            json!({ "zone": zid, "padding": -5 })
        )
        .is_err()
    );
}

#[test]
fn zone_arrange_layer_order_and_undo() {
    let mut s = Session::blank_seeded(207);
    let z1 = ok(&mut s, "zone.create", json!({ "title": "Z1" }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let z2 = ok(&mut s, "zone.create", json!({ "title": "Z2" }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let z3 = ok(&mut s, "zone.create", json!({ "title": "Z3" }))["id"]
        .as_str()
        .unwrap()
        .to_string();

    let ids = |s: &Session| -> Vec<String> {
        zones_of(s, 0)
            .into_iter()
            .map(|z| z["id"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(ids(&s), vec![z1.clone(), z2.clone(), z3.clone()]);

    // 置于顶层
    assert_eq!(
        ok(&mut s, "zone.arrangeFront", json!({ "zone": z1 }))["changed"],
        true
    );
    assert_eq!(ids(&s), vec![z2.clone(), z3.clone(), z1.clone()]);
    assert_eq!(
        ok(&mut s, "zone.arrangeFront", json!({ "zone": z1 }))["changed"],
        false
    );

    // 置于底层
    assert_eq!(
        ok(&mut s, "zone.arrangeBack", json!({ "zone": z1 }))["changed"],
        true
    );
    assert_eq!(ids(&s), vec![z1.clone(), z2.clone(), z3.clone()]);

    // 上移一层
    assert_eq!(
        ok(&mut s, "zone.arrangeForward", json!({ "zone": z1 }))["changed"],
        true
    );
    assert_eq!(ids(&s), vec![z2.clone(), z1.clone(), z3.clone()]);

    // 下移一层
    assert_eq!(
        ok(&mut s, "zone.arrangeBackward", json!({ "zone": z3 }))["changed"],
        true
    );
    assert_eq!(ids(&s), vec![z2.clone(), z3.clone(), z1.clone()]);

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(ids(&s), vec![z2, z1, z3]);
}
