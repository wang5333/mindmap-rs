use super::*;

#[test]
fn map_show_rel_title_and_text_color_follow_branch() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    // map.showRelTitle 默认开启，不传参数则切换为关闭
    let v = ok(&mut s, "map.showRelTitle", json!({}));
    assert_eq!(v["enabled"], false);
    assert_eq!(v["changed"], true);
    assert_eq!(
        s.doc().sheets()[0].extra.get("showRelationshipTitle"),
        Some(&Value::Bool(false))
    );

    let v = ok(&mut s, "map.showRelTitle", json!({ "enabled": true }));
    assert_eq!(v["enabled"], true);
    assert_eq!(v["changed"], true);
    assert!(
        s.doc().sheets()[0]
            .extra
            .get("showRelationshipTitle")
            .is_none()
    );

    // text.colorFollowBranch
    let v = ok(&mut s, "text.colorFollowBranch", json!({ "topic": r }));
    assert_eq!(v["enabled"], true);
    assert_eq!(v["changed"], true);
    let rk = s.doc().find(&r).unwrap();
    assert_eq!(
        s.doc().topic(rk).unwrap().extra["style"]["properties"]["fo:color"],
        "follow-branch"
    );

    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().topic(rk).unwrap().extra.get("style").is_none());
}

#[test]
fn style_branch_width_and_colored() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let c = add(&mut s, &r, "分支");

    let v = ok(
        &mut s,
        "style.branchWidth",
        json!({ "topic": c, "value": "thick", "tapered": true }),
    );
    assert_eq!(v["width"], "4pt");
    assert_eq!(v["changed"], true);

    let ck = s.doc().find(&c).unwrap();
    assert_eq!(
        s.doc().topic(ck).unwrap().extra["style"]["properties"]["line-width"],
        "4pt"
    );
    assert_eq!(
        s.doc().topic(ck).unwrap().extra["style"]["properties"]["line-tapered"],
        "tapered"
    );

    let v = ok(
        &mut s,
        "style.branchColored",
        json!({ "topic": c, "value": "bay" }),
    );
    assert_eq!(v["palette"], "bay");
    assert_eq!(v["changed"], true);
    assert!(
        s.doc().topic(ck).unwrap().extra["style"]["properties"]["multi-line-colors"]
            .as_str()
            .unwrap()
            .contains("#2277ac")
    );

    // 非法色板拒绝
    assert!(
        run(
            &mut s,
            "style.branchColored",
            json!({ "topic": c, "value": "unknown" })
        )
        .is_err()
    );
}

#[test]
fn style_summary_shape_and_line() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "A");
    let sum_id = ok(&mut s, "topic.addSummary", json!({ "topic": r }))["id"]
        .as_str()
        .unwrap()
        .to_string();

    let v = ok(
        &mut s,
        "style.summary.shape",
        json!({ "topic": sum_id, "value": "curly" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(
        v["properties"]["shape-class"],
        "org.xmind.summaryShape.curly"
    );

    let v = ok(
        &mut s,
        "style.summary.line",
        json!({ "topic": sum_id, "color": "#112233", "width": "2pt", "pattern": "dash" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["line-color"], "#112233");
    assert_eq!(v["properties"]["line-width"], "2pt");
    assert_eq!(v["properties"]["line-pattern"], "dash");

    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    let rk = s.doc().find(&r).unwrap();
    let props = &s.doc().topic(rk).unwrap().extra["summaries"][0]["style"]["properties"];
    assert!(props.get("line-color").is_none());
    assert_eq!(props["shape-class"], "org.xmind.summaryShape.curly");
}

#[test]
fn style_zone_fill_and_border() {
    let mut s = Session::blank();
    let zid = ok(&mut s, "zone.create", json!({ "title": "分区" }))["id"]
        .as_str()
        .unwrap()
        .to_string();

    let v = ok(
        &mut s,
        "style.zone.fill",
        json!({ "zone": zid, "color": "#DDEEFF", "opacity": "0.6", "pattern": "solid" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["svg:fill"], "#DDEEFF");
    assert_eq!(v["properties"]["svg:opacity"], "0.6");
    assert_eq!(v["properties"]["fill-pattern"], "solid");

    let v = ok(
        &mut s,
        "style.zone.border",
        json!({ "zone": zid, "color": "#334455", "width": "1.5pt", "pattern": "dot" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["line-color"], "#334455");
    assert_eq!(v["properties"]["line-width"], "1.5pt");
    assert_eq!(v["properties"]["line-pattern"], "dot");

    // 清除边框颜色
    let v = ok(
        &mut s,
        "style.zone.border",
        json!({ "zone": zid, "color": "" }),
    );
    assert_eq!(v["changed"], true);
    assert!(v["properties"].get("line-color").is_none());
}

#[test]
fn style_grid_columns_and_cell_align() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let v = ok(
        &mut s,
        "style.grid.columns",
        json!({ "topic": r, "columns": 4 }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["columns"], 4);
    assert_eq!(v["content"]["grid-number-of-columns"], 4);

    let v = ok(
        &mut s,
        "style.grid.cellAlign",
        json!({ "topic": r, "align": "center-right" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["align"], "center-right");
    assert_eq!(v["content"]["grid-cell-content-align"], "center-right");

    // 边界与非法值拒绝
    assert!(
        run(
            &mut s,
            "style.grid.columns",
            json!({ "topic": r, "columns": 0 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "style.grid.cellAlign",
            json!({ "topic": r, "align": "middle" })
        )
        .is_err()
    );

    // 清除两个字段后扩展应被移除
    ok(&mut s, "style.grid.columns", json!({ "topic": r }));
    ok(&mut s, "style.grid.cellAlign", json!({ "topic": r }));
    let rk = s.doc().find(&r).unwrap();
    assert!(s.doc().topic(rk).unwrap().extra.get("extensions").is_none());
}
