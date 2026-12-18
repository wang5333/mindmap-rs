use super::*;

fn setup_rel_doc() -> (Session, String) {
    let mut s = Session::blank_seeded(51);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "起点");
    let b = add(&mut s, &r, "终点");
    let rel_id = ok(&mut s, "rel.add", json!({ "topic": [a, b] }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    (s, rel_id)
}

fn setup_boundary_doc() -> (Session, String, String) {
    let mut s = Session::blank_seeded(52);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "分支甲");
    let b_id = ok(&mut s, "boundary.add", json!({ "topic": a }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    (s, r, b_id)
}

#[test]
fn rel_shape_line_arrows_text_roundtrip_and_undo() {
    let (mut s, rel_id) = setup_rel_doc();

    // 1. style.rel.shape（含别名规范化与清除）
    let v = ok(
        &mut s,
        "style.rel.shape",
        json!({ "relationship": rel_id, "value": "z" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(
        v["properties"]["shape-class"],
        "org.xmind.relationshipShape.zigzag"
    );
    assert!(
        run(
            &mut s,
            "style.rel.shape",
            json!({ "relationship": rel_id, "value": "invalid" })
        )
        .is_err()
    );

    // 2. style.rel.line
    let v = ok(
        &mut s,
        "style.rel.line",
        json!({ "relationship": rel_id, "color": "#FF5500", "width": "2pt", "pattern": "dash" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["line-color"], "#FF5500");
    assert_eq!(v["properties"]["line-width"], "2pt");
    assert_eq!(v["properties"]["line-pattern"], "dash");
    assert!(run(&mut s, "style.rel.line", json!({ "relationship": rel_id })).is_err());

    // 3. style.rel.arrows
    let v = ok(
        &mut s,
        "style.rel.arrows",
        json!({ "relationship": rel_id, "begin": "dot", "end": "triangle" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(
        v["properties"]["arrow-begin-class"],
        "org.xmind.arrowShape.dot"
    );
    assert_eq!(
        v["properties"]["arrow-end-class"],
        "org.xmind.arrowShape.triangle"
    );
    assert!(
        run(
            &mut s,
            "style.rel.arrows",
            json!({ "relationship": rel_id, "end": "bad" })
        )
        .is_err()
    );

    // 4. style.rel.text
    let v = ok(
        &mut s,
        "style.rel.text",
        json!({
            "relationship": rel_id,
            "fontFamily": "PingFang SC",
            "fontSize": "14pt",
            "fontWeight": "bold",
            "fontStyle": "italic",
            "color": "#112233",
            "align": "center",
            "decoration": "underline"
        }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["fo:font-family"], "PingFang SC");
    assert_eq!(v["properties"]["fo:font-size"], "14pt");
    assert_eq!(v["properties"]["fo:font-weight"], "bold");
    assert_eq!(v["properties"]["fo:font-style"], "italic");
    assert_eq!(v["properties"]["fo:color"], "#112233");
    assert_eq!(v["properties"]["fo:text-align"], "center");
    assert_eq!(v["properties"]["fo:text-decoration"], "underline");

    // 持久化与重开验证
    let dir = TempDir::new("rel-style");
    let path = dir.path("rel.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let reopened = Session::open(path.as_ref()).unwrap();
    let rel_props = &reopened.doc().sheets()[0].extra["relationships"][0]["style"]["properties"];
    assert_eq!(
        rel_props["shape-class"],
        "org.xmind.relationshipShape.zigzag"
    );
    assert_eq!(rel_props["line-color"], "#FF5500");
    assert_eq!(
        rel_props["arrow-end-class"],
        "org.xmind.arrowShape.triangle"
    );
    assert_eq!(rel_props["fo:color"], "#112233");

    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]["style"]["properties"]
            .get("fo:color")
            .is_none()
    );
    // 清除 shape-class
    let v = ok(&mut s, "style.rel.shape", json!({ "relationship": rel_id }));
    assert_eq!(v["changed"], true);
    assert!(v["properties"].get("shape-class").is_none());
}

#[test]
fn boundary_shape_fill_border_text_roundtrip_and_undo() {
    let (mut s, owner, b_id) = setup_boundary_doc();

    // 5. style.boundary.shape（含别名规范化）
    let v = ok(
        &mut s,
        "style.boundary.shape",
        json!({ "topic": owner, "boundary": b_id, "value": "wave" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(
        v["properties"]["shape-class"],
        "org.xmind.boundaryShape.waves"
    );
    assert!(
        run(
            &mut s,
            "style.boundary.shape",
            json!({ "topic": owner, "boundary": b_id, "value": "star" })
        )
        .is_err()
    );

    // 6. style.boundary.fill
    let v = ok(
        &mut s,
        "style.boundary.fill",
        json!({ "topic": owner, "boundary": b_id, "color": "#FFEEAA", "opacity": "0.5", "pattern": "solid" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["svg:fill"], "#FFEEAA");
    assert_eq!(v["properties"]["svg:opacity"], "0.5");
    assert_eq!(v["properties"]["fill-pattern"], "solid");
    assert!(
        run(
            &mut s,
            "style.boundary.fill",
            json!({ "topic": owner, "boundary": b_id, "opacity": "1.5" })
        )
        .is_err()
    );

    // 7. style.boundary.border
    let v = ok(
        &mut s,
        "style.boundary.border",
        json!({ "topic": owner, "boundary": b_id, "color": "#336699", "width": "3", "pattern": "dot" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["line-color"], "#336699");
    assert_eq!(v["properties"]["line-width"], "3");
    assert_eq!(v["properties"]["line-pattern"], "dot");

    // 8. style.boundary.text
    let v = ok(
        &mut s,
        "style.boundary.text",
        json!({
            "topic": owner,
            "boundary": b_id,
            "fontSize": "16pt",
            "color": "#222222",
            "align": "left"
        }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["properties"]["fo:font-size"], "16pt");
    assert_eq!(v["properties"]["fo:color"], "#222222");
    assert_eq!(v["properties"]["fo:text-align"], "left");

    // 保存重开验证
    let dir = TempDir::new("boundary-style");
    let path = dir.path("boundary.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let reopened = Session::open(path.as_ref()).unwrap();
    let b_props = &field(&reopened, &owner, "boundaries").unwrap()[0]["style"]["properties"];
    assert_eq!(b_props["shape-class"], "org.xmind.boundaryShape.waves");
    assert_eq!(b_props["svg:fill"], "#FFEEAA");
    assert_eq!(b_props["line-color"], "#336699");
    assert_eq!(b_props["fo:font-size"], "16pt");

    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    let b_after = &field(&s, &owner, "boundaries").unwrap()[0]["style"]["properties"];
    assert!(b_after.get("fo:font-size").is_none());
}

#[test]
fn map_compact_toggles_and_persists() {
    let mut s = Session::blank_seeded(53);
    assert_eq!(sheet_field(&s, 0, "compactLayoutModeLevel"), None);

    // 省略 enabled 切换为开启 -> "Second"
    let v = ok(&mut s, "map.compact", json!({}));
    assert_eq!(v["enabled"], true);
    assert_eq!(v["level"], "Second");
    assert_eq!(v["changed"], true);
    assert_eq!(
        sheet_field(&s, 0, "compactLayoutModeLevel"),
        Some(json!("Second"))
    );

    // 再次开启幂等
    let v = ok(&mut s, "map.compact", json!({ "enabled": true }));
    assert_eq!(v["changed"], false);

    // 切换关闭 -> 移除字段，回到默认 "Third"
    let v = ok(&mut s, "map.compact", json!({}));
    assert_eq!(v["enabled"], false);
    assert_eq!(v["level"], "Third");
    assert_eq!(v["changed"], true);
    assert_eq!(sheet_field(&s, 0, "compactLayoutModeLevel"), None);

    // 撤销回到开启
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        sheet_field(&s, 0, "compactLayoutModeLevel"),
        Some(json!("Second"))
    );
}

#[test]
fn map_texture_sets_updates_clears_and_preserves_other_extensions() {
    let mut s = from_content(
        r#"[{"id":"s","class":"sheet","rootTopic":{"id":"r","title":"根"},"extensions":[{"provider":"org.xmind.ui.other","content":{"keep":true}}]}]"#,
    );

    // 设置网格纹理
    let v = ok(
        &mut s,
        "map.texture",
        json!({ "style": "grid", "color": "#CCCCCC", "opacity": 0.4, "density": "normal" }),
    );
    assert_eq!(v["enabled"], true);
    assert_eq!(v["changed"], true);
    assert_eq!(v["texture"]["style"], "grid");
    assert_eq!(v["texture"]["color"], "#CCCCCC");
    assert_eq!(v["texture"]["opacity"], 0.4);
    assert_eq!(v["texture"]["density"], "normal");

    // 局部更新为圆点与密集，保留 color/opacity
    let v = ok(
        &mut s,
        "map.texture",
        json!({ "style": "dots", "density": "dense" }),
    );
    assert_eq!(v["texture"]["style"], "dots");
    assert_eq!(v["texture"]["color"], "#CCCCCC");
    assert_eq!(v["texture"]["density"], "dense");

    // 非法参数拒绝
    assert!(run(&mut s, "map.texture", json!({})).is_err());
    assert!(run(&mut s, "map.texture", json!({ "style": "stripes" })).is_err());
    assert!(run(&mut s, "map.texture", json!({ "opacity": 1.2 })).is_err());
    assert!(run(&mut s, "map.texture", json!({ "density": "ultra" })).is_err());

    // 清除纹理且保留其他扩展
    let v = ok(&mut s, "map.texture", json!({ "style": "none" }));
    assert_eq!(v["enabled"], false);
    assert_eq!(v["changed"], true);
    let exts = sheet_field(&s, 0, "extensions").unwrap();
    let arr = exts.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["provider"], "org.xmind.ui.other");

    // 撤销恢复纹理
    ok(&mut s, "edit.undo", json!({}));
    let exts = sheet_field(&s, 0, "extensions").unwrap();
    assert_eq!(exts.as_array().unwrap().len(), 2);
}
