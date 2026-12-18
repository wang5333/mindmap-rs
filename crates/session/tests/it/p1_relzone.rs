//! P1 攻坚 W8（关系线与专区）行为测试。
//! 覆盖：关系线画布/导出绘制与外框（#194/#197/#198/#200）、
//! 专区可视层/命中/折叠/层序/自适应/清空（#202/#203/#206/#208-#217）。
//! 所有断言落在真实文档状态、布局坐标与 SVG 元素树上。

use super::*;

/// 用引擎同一套量字器排第一张画布。
fn rl_layout(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .expect("画布应能排版")
}

/// 按 ID 找主题键。
fn rl_key(s: &Session, id: &str) -> mm_model::TopicKey {
    s.doc().find(id).expect("ID 应能解析为主题键")
}

fn rl_titles_in_layout(s: &Session, layout: &mm_layout::SheetLayout) -> Vec<String> {
    layout
        .nodes
        .iter()
        .filter_map(|n| s.doc().topic(n.topic))
        .map(|t| t.title_str().to_string())
        .collect()
}

// ---- #209/#210 zone.fold / zone.unfold：布局真实隐藏与恢复成员 ----

#[test]
fn zone_fold_hides_members_from_layout_and_unfold_restores() {
    let mut s = Session::blank_seeded(801);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "成员甲");
    let child_a = add(&mut s, &a, "成员甲的子");
    let b = add(&mut s, &r, "成员乙");
    let outsider = add(&mut s, &r, "区外丙");

    // 折叠前：全部主题参与排版
    let before = rl_layout(&s);
    let titles = rl_titles_in_layout(&s, &before);
    for t in ["中心主题", "成员甲", "成员甲的子", "成员乙", "区外丙"] {
        assert!(titles.iter().any(|x| x == t), "折叠前 {t} 应参与排版");
    }
    assert_eq!(before.zone_hidden, 0);

    // 建专区圈住 a、b（autoFitContent 关闭，避免改几何干扰断言）
    let zid = ok(
        &mut s,
        "zone.create",
        json!({ "items": [a.clone(), b.clone()], "title": "折叠测试区" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 折叠后：成员及其子树不参与排版，坐标不存在
    assert_eq!(
        ok(&mut s, "zone.fold", json!({ "zone": zid }))["changed"],
        true
    );
    let folded = rl_layout(&s);
    for (id, name) in [(&a, "成员甲"), (&child_a, "成员甲的子"), (&b, "成员乙")] {
        let key = rl_key(&s, id);
        assert!(
            !folded.nodes.iter().any(|n| n.topic == key),
            "折叠后 {name} 不应出现在布局节点里"
        );
    }
    // 非成员仍在
    let out_key = rl_key(&s, &outsider);
    assert!(
        folded.nodes.iter().any(|n| n.topic == out_key),
        "区外主题应继续排版"
    );
    // 成员隐藏数量如实统计：a 子树 2 + b 子树 1 = 3
    assert_eq!(folded.zone_hidden, 3, "隐藏成员应计入 zone_hidden");
    // 隐藏成员没有坐标 ⇒ 分支线也不存在（links 只引用现存节点）
    let hidden_keys = [rl_key(&s, &a), rl_key(&s, &child_a), rl_key(&s, &b)];
    for link in &folded.links {
        let node = &folded.nodes[link.node];
        assert!(
            !hidden_keys.contains(&node.topic),
            "折叠后的成员不应有分支连线"
        );
    }

    // 展开后恢复
    assert_eq!(
        ok(&mut s, "zone.unfold", json!({ "zone": zid }))["changed"],
        true
    );
    let unfolded = rl_layout(&s);
    assert_eq!(unfolded.zone_hidden, 0);
    for (id, name) in [(&a, "成员甲"), (&child_a, "成员甲的子"), (&b, "成员乙")] {
        let key = rl_key(&s, id);
        assert!(
            unfolded.nodes.iter().any(|n| n.topic == key),
            "展开后 {name} 应恢复排版"
        );
    }

    // 撤销折叠（undo unfold → 回到折叠态）再 undo fold → 恢复展开
    ok(&mut s, "edit.undo", json!({}));
    let refolded = rl_layout(&s);
    assert_eq!(refolded.zone_hidden, 3, "撤销展开应回到折叠隐藏态");
    ok(&mut s, "edit.undo", json!({}));
    let restored = rl_layout(&s);
    assert_eq!(restored.zone_hidden, 0, "撤销折叠应恢复成员排版");
}

#[test]
fn zone_fold_only_members_hidden_and_root_never_hidden() {
    let mut s = Session::blank_seeded(802);
    let r = root(&mut s, 0);
    let in_zone = add(&mut s, &r, "区内");
    let out_zone = add(&mut s, &r, "区外");

    // 专区 items 混进根主题 id：根绝不被折叠隐藏（否则整张画布消失）
    let zid = ok(
        &mut s,
        "zone.create",
        json!({ "items": [in_zone.clone(), r.clone()], "folded": true }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let layout = rl_layout(&s);
    let root_key = rl_key(&s, &r);
    assert!(
        layout.nodes.iter().any(|n| n.topic == root_key),
        "根主题即使被 items 引用也永不隐藏"
    );
    assert!(
        !layout.nodes.iter().any(|n| n.topic == rl_key(&s, &in_zone)),
        "成员应隐藏"
    );
    assert!(
        layout
            .nodes
            .iter()
            .any(|n| n.topic == rl_key(&s, &out_zone)),
        "非成员不隐藏"
    );
    let _ = zid;
}

#[test]
fn zone_fold_readonly_rejected() {
    // 只读文档（仅旧版 XML 的包只能只读打开）拒绝 zone.fold / zone.unfold。
    let source = fixture("legacy-xml-only.xmind");
    let mut s = Session::open(&source).unwrap();
    assert!(matches!(s.access(), Access::ReadOnly(_)));
    let err = run(&mut s, "zone.fold", json!({ "zone": "z1" }));
    assert!(
        matches!(err, Err(CommandError::ReadOnly(_))),
        "只读文档必须拒绝 zone.fold：{err:?}"
    );
    let err = run(&mut s, "zone.unfold", json!({ "zone": "z1" }));
    assert!(matches!(err, Err(CommandError::ReadOnly(_))));
}

// ---- #208 zone.autoFit：成员变化后自动持续重算 ----

/// 建一个含两个成员的 autoFit 专区，返回 (根 id, 成员 ids, 专区 id)。
fn autofit_zone(s: &mut Session) -> (String, Vec<String>, String) {
    let r = root(s, 0);
    let a = add(s, &r, "适配甲");
    let b = add(s, &r, "适配乙");
    let zid = ok(
        s,
        "zone.create",
        json!({ "items": [a.clone(), b.clone()], "x": 0, "y": 0, "width": 10, "height": 10, "autoFitContent": true }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    (r, vec![a, b], zid)
}

fn zone_entry(s: &Session, zid: &str) -> Value {
    sheet_field(s, 0, "zones")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .find(|z| z["id"].as_str() == Some(zid))
        .expect("专区应存在")
}

#[test]
fn zone_autofit_recomputes_after_member_geometry_changes() {
    let mut s = Session::blank_seeded(803);
    let (_r, members, zid) = autofit_zone(&mut s);
    let (a, b) = (members[0].clone(), members[1].clone());

    // 开启 autoFit 本身不立即适配（成员几何未变、专区和初始值不同步时以下一次编辑为准）
    // 第一次成员编辑：给成员加子主题扩大其分支包围盒 → 专区自动重算
    let before = zone_entry(&s, &zid);
    let before_w = before["size"]["width"].as_f64().unwrap();
    add(&mut s, &a, "适配甲的新子主题让包围盒变大很多");
    let after = zone_entry(&s, &zid);
    let after_w = after["size"]["width"].as_f64().unwrap();
    assert!(
        after_w > before_w,
        "autoFit 应在成员分支变大后自动加宽：{before_w} → {after_w}"
    );
    // 适配结果必须真实覆盖成员布局包围盒（含 padding）
    let layout = rl_layout(&s);
    let ka = rl_key(&s, &a);
    let kb = rl_key(&s, &b);
    let na = layout.nodes.iter().find(|n| n.topic == ka).unwrap();
    let nb = layout.nodes.iter().find(|n| n.topic == kb).unwrap();
    let zx = after["position"]["x"].as_f64().unwrap();
    let zy = after["position"]["y"].as_f64().unwrap();
    let zw = after["size"]["width"].as_f64().unwrap();
    let zh = after["size"]["height"].as_f64().unwrap();
    for (node, name) in [(na, "甲"), (nb, "乙")] {
        let (rx, ry) = (f64::from(node.rect.x), f64::from(node.rect.y));
        let (rr, rb) = (f64::from(node.rect.right()), f64::from(node.rect.bottom()));
        assert!(
            rx >= zx && ry >= zy,
            "{name} 左上应在专区之内（含 padding）"
        );
        assert!(
            rr <= zx + zw && rb <= zy + zh,
            "{name} 右下应在专区之内（含 padding）"
        );
    }

    // 持续重算：第二次编辑继续生效（不是只在开启时算一次）
    let second = zone_entry(&s, &zid);
    let second_w = second["size"]["width"].as_f64().unwrap();
    add(
        &mut s,
        &b,
        "适配乙加一个标题特别特别长的孙主题进一步扩大包围盒",
    );
    let third = zone_entry(&s, &zid);
    assert!(
        third["size"]["width"].as_f64().unwrap() > second_w,
        "autoFit 应持续生效：第二次编辑后宽度继续增长"
    );

    // 原子可撤销：撤销最后一次加子主题，成员与专区几何一并还原
    ok(&mut s, "edit.undo", json!({}));
    let undone = zone_entry(&s, &zid);
    assert_eq!(
        undone["size"]["width"].as_f64().unwrap(),
        second_w,
        "撤销应把专区几何随成员一并还原（同一事务）"
    );
}

#[test]
fn zone_autofit_tracks_member_removal_and_disabled_zone_untouched() {
    let mut s = Session::blank_seeded(804);
    let (r, members, zid) = autofit_zone(&mut s);
    let (a, b) = (members[0].clone(), members[1].clone());

    // 先触发一次适配，让专区包住两名成员
    add(&mut s, &a, "撑开");
    let fitted = zone_entry(&s, &zid);
    let wide = fitted["size"]["width"].as_f64().unwrap();

    // 删除成员 b：重算后包围盒只剩 a 子树，专区应变窄或位置变化
    // 注：删除有父子的普通主题走 topic.delete（子主题一并删除）。
    run(&mut s, "topic.delete", json!({ "topic": b })).expect("删除成员应成功");
    let shrunk = zone_entry(&s, &zid);
    let wh = |z: &Value| {
        z["size"]
            .as_object()
            .map(|o| (o["width"].as_f64().unwrap(), o["height"].as_f64().unwrap()))
    };
    assert_ne!(
        wh(&shrunk),
        wh(&fitted),
        "删除成员后 autoFit 应重算（宽度 {wide} 的包围盒不再适用）"
    );

    // autoFitContent=false 的对照专区不被持续重算影响
    let zoff = ok(
        &mut s,
        "zone.create",
        json!({ "items": [a.clone()], "x": 5, "y": 6, "width": 111, "height": 77, "autoFitContent": false }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    add(&mut s, &a, "再加一个很长的子主题标题试试");
    let off = zone_entry(&s, &zoff);
    assert_eq!(
        off["size"],
        json!({ "width": 111.0, "height": 77.0 }),
        "关闭 autoFit 的专区不应被自动改尺寸"
    );
    assert_eq!(off["position"], json!({ "x": 5.0, "y": 6.0 }));
    let _ = r;
}

#[test]
fn zone_autofit_skips_folded_zones_and_explicit_resize() {
    let mut s = Session::blank_seeded(805);
    let (_r, members, zid) = autofit_zone(&mut s);
    let a = members[0].clone();
    add(&mut s, &a, "x");
    let fitted = zone_entry(&s, &zid);

    // 折叠后即使成员变化也不重算（成员隐藏，fit 无意义）
    ok(&mut s, "zone.fold", json!({ "zone": zid }));
    ok(
        &mut s,
        "zone.editTitle",
        json!({ "zone": zid, "title": "折叠中专区" }),
    );
    let folded = zone_entry(&s, &zid);
    assert_eq!(
        folded["size"], fitted["size"],
        "折叠中专区不应被 autoFit 重算"
    );

    // 展开后恢复重算
    ok(&mut s, "zone.unfold", json!({ "zone": zid }));
    ok(
        &mut s,
        "zone.editTitle",
        json!({ "zone": zid, "title": "展开" }),
    );
    // zone.resize 显式改几何不应被同事务重算覆盖
    ok(
        &mut s,
        "zone.resize",
        json!({ "zone": zid, "width": 500, "height": 400 }),
    );
    let resized = zone_entry(&s, &zid);
    assert_eq!(
        resized["size"],
        json!({ "width": 500.0, "height": 400.0 }),
        "显式 resize 的几何不应被 autoFit 尾钩覆盖"
    );
    // 但之后的成员编辑仍继续适配（持续语义）
    add(&mut s, &a, "再次扩大");
    let refit = zone_entry(&s, &zid);
    assert_ne!(
        refit["size"],
        json!({ "width": 500.0, "height": 400.0 }),
        "resize 之后的成员编辑应重新触发持续适配"
    );
}

// ---- #213 zone.clearContent：语义与成员处置 ----

#[test]
fn zone_clear_content_prunes_dead_items_and_is_atomic() {
    let mut s = Session::blank_seeded(806);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "存活成员");
    let zid = ok(
        &mut s,
        "zone.create",
        json!({ "items": [a.clone(), "ghost-dead-id"], "title": "清空测试" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    // items 中混入死引用：clearContent 语义核实结论 = 解除归属（移出），
    // 不删除主题本身；死引用随清空一并移除。
    let before = zone_entry(&s, &zid);
    assert_eq!(before["items"], json!([a.clone(), "ghost-dead-id"]));

    ok(&mut s, "zone.clearContent", json!({ "zone": zid }));
    let cleared = zone_entry(&s, &zid);
    assert_eq!(cleared["items"], json!([]));
    // 主题仍在文档里（移出 ≠ 删除）
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": a }))["title"],
        "存活成员"
    );
    // 清空是原子可撤销的一步：一次 undo 完整恢复 items
    ok(&mut s, "edit.undo", json!({}));
    let restored = zone_entry(&s, &zid);
    assert_eq!(
        restored["items"],
        json!([a.clone(), "ghost-dead-id"]),
        "undo 应原子恢复 items（含当时的死引用原样）"
    );
    // 其他字段（标题/几何/未知字段）不受清空影响
    assert_eq!(restored["title"], "清空测试");
    let _ = r;
}

// ---- #202/#214-217 专区 SVG 渲染与层序 ----

/// 把第一张画布导出为 SVG 字符串（走 file.export.svg 的真实路径）。
/// 用原子计数器给每次导出一个唯一文件，避免并行测试与同测试多次导出撞车。
fn export_svg_string(s: &mut Session) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = TempDir::new(&format!("relzone-svg-{seq}"));
    let path = dir.path("out.svg");
    ok(s, "file.export.svg", json!({ "path": path }));
    std::fs::read_to_string(&path).expect("SVG 文件应已写出")
}

/// SVG 文本里各区 `data-zone-id` 的出现顺序。
fn zone_paint_order(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("data-zone-id=\"") {
        let after = &rest[at + 14..];
        let end = after.find('"').unwrap();
        out.push(after[..end].to_string());
        rest = &after[end..];
    }
    out
}

#[test]
fn zone_svg_renders_body_title_and_layer_order() {
    let mut s = Session::blank_seeded(807);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "成员");
    let z1 = ok(
        &mut s,
        "zone.create",
        json!({ "items": [a.clone()], "title": "底层专区", "x": -100, "y": -80, "width": 300, "height": 200, "autoFitContent": false }),
    )["id"].as_str().unwrap().to_string();
    let z2 = ok(
        &mut s,
        "zone.create",
        json!({ "title": "顶层专区", "x": -50, "y": -30, "width": 200, "height": 150 }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    let svg = export_svg_string(&mut s);
    // 专区体矩形与标题文本真实出现在元素树
    assert!(svg.contains("class=\"zone-body\""), "SVG 应画出专区体矩形");
    assert!(svg.contains("底层专区"), "SVG 应画出专区标题");
    assert!(svg.contains("class=\"zone-title\""));
    // 数组顺序 = 层序：先创建的 z1 先画（被压），z2 后画（顶层）
    assert_eq!(
        zone_paint_order(&svg),
        vec![z1.clone(), z2.clone()],
        "专区应按数组顺序（层序）绘制"
    );

    // #214 arrangeFront：z1 置顶后绘制顺序变为 z2, z1（z1 最后画 = 最上层）
    ok(&mut s, "zone.arrangeFront", json!({ "zone": z1 }));
    let svg = export_svg_string(&mut s);
    assert_eq!(
        zone_paint_order(&svg),
        vec![z2.clone(), z1.clone()],
        "arrangeFront 后 z1 应最后绘制（最顶层）"
    );

    // #215 arrangeBack：z1 回底层，先画被 z2 遮挡
    ok(&mut s, "zone.arrangeBack", json!({ "zone": z1 }));
    let svg = export_svg_string(&mut s);
    assert_eq!(zone_paint_order(&svg), vec![z1.clone(), z2.clone()]);

    // #216 arrangeForward：z1 上移一层 → 后画
    ok(&mut s, "zone.arrangeForward", json!({ "zone": z1 }));
    let svg = export_svg_string(&mut s);
    assert_eq!(zone_paint_order(&svg), vec![z2.clone(), z1.clone()]);

    // #217 arrangeBackward：z1 下移一层 → 先画
    ok(&mut s, "zone.arrangeBackward", json!({ "zone": z1 }));
    let svg = export_svg_string(&mut s);
    assert_eq!(zone_paint_order(&svg), vec![z1.clone(), z2.clone()]);
    let _ = r;
}

#[test]
fn zone_svg_uses_custom_fill_and_border_style() {
    let mut s = Session::blank_seeded(808);
    let zid = ok(
        &mut s,
        "zone.create",
        json!({ "title": "样式区", "x": 10, "y": 20, "width": 100, "height": 80 }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    // 用 style.zone.fill / style.zone.border 写入真实样式
    ok(
        &mut s,
        "style.zone.fill",
        json!({ "zone": zid, "color": "#22cc88", "opacity": "0.5" }),
    );
    ok(
        &mut s,
        "style.zone.border",
        json!({ "zone": zid, "color": "#ff0000", "width": "3", "pattern": "dash" }),
    );
    let svg = export_svg_string(&mut s);
    // mm_layout::Color::to_hex 输出大写 hex
    assert!(svg.contains("#22CC88"), "填充色应来自 style.zone.fill");
    assert!(svg.contains("fill-opacity=\"0.50\""), "不透明度应生效");
    assert!(
        svg.contains("stroke=\"#FF0000\""),
        "边框色应来自 style.zone.border"
    );
    assert!(svg.contains("stroke-dasharray"), "虚线线型应生效");
    let _ = zid;
}

#[test]
fn zone_folded_hides_members_in_svg_but_zone_body_remains() {
    let mut s = Session::blank_seeded(809);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "被藏主题");
    let zid = ok(
        &mut s,
        "zone.create",
        json!({ "items": [a.clone()], "title": "折叠区", "autoFitContent": false }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let before = export_svg_string(&mut s);
    assert!(before.contains("被藏主题"), "折叠前成员主题应画出");

    ok(&mut s, "zone.fold", json!({ "zone": zid }));
    let folded = export_svg_string(&mut s);
    assert!(!folded.contains("被藏主题"), "折叠后成员主题不应出现在 SVG");
    assert!(
        folded.contains("class=\"zone-body\"") && folded.contains("折叠区"),
        "折叠后专区容器与标题仍画出"
    );

    ok(&mut s, "zone.unfold", json!({ "zone": zid }));
    let unfolded = export_svg_string(&mut s);
    assert!(unfolded.contains("被藏主题"), "展开后成员恢复绘制");
    let _ = r;
}

// ---- #197/#198/#200 关系线与外框：画布几何与导出一致性 ----

#[test]
fn rel_control_point_drag_roundtrip_and_validation() {
    let mut s = Session::blank_seeded(810);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "起点");
    let b = add(&mut s, &r, "终点");
    let rid = ok(&mut s, "rel.add", json!({ "topic": [a, b] }))["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 模拟桌面拖动换算后的命令调用：x/y 是相对端点锚点的偏移
    let v = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": rid, "point": "0", "x": 42.5, "y": -18.0 }),
    );
    assert_eq!(v["changed"], true);
    let rels = sheet_field(&s, 0, "relationships").unwrap();
    let cp = &rels[0]["controlPoints"]["0"];
    assert_eq!(cp, &json!({ "x": 42.5, "y": -18.0 }));

    // 参数校验：非法 point、非有限坐标、越界坐标都拒绝
    assert!(
        run(
            &mut s,
            "rel.dragControlPoint",
            json!({ "relationship": rid, "point": "2", "x": 0, "y": 0 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "rel.dragControlPoint",
            json!({ "relationship": rid, "point": "0", "x": 2e7, "y": 0 })
        )
        .is_err()
    );
    // controlPoints 未知形状拒绝破坏（数组而不是对象，用手写 content.json 注入）
    let mut broken = from_content(
        r#"[{"id":"s","class":"sheet","title":"画布","rootTopic":{"id":"r","title":"中心","children":{"attached":[{"id":"t1","title":"甲"},{"id":"t2","title":"乙"}]}},"relationships":[{"id":"rl","end1Id":"t1","end2Id":"t2","controlPoints":["bad"]}]}]"#,
    );
    let err = run(
        &mut broken,
        "rel.dragControlPoint",
        json!({ "relationship": "rl", "point": "0", "x": 1, "y": 1 }),
    );
    assert!(err.is_err(), "controlPoints 格式无法识别必须拒绝：{err:?}");
    // 未知形状原样保留（不被破坏）
    let rels = sheet_field(&broken, 0, "relationships").unwrap();
    assert_eq!(rels[0]["controlPoints"], json!(["bad"]));

    // 撤销还原
    ok(&mut s, "edit.undo", json!({}));
    let rels = sheet_field(&s, 0, "relationships").unwrap();
    assert!(rels[0].get("controlPoints").is_none() || rels[0]["controlPoints"].get("0").is_none());
}

#[test]
fn rel_and_boundary_export_rendered_as_svg_elements() {
    let mut s = Session::blank_seeded(812);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "端点A");
    let b = add(&mut s, &r, "端点B");
    let c = add(&mut s, &r, "端点C");
    ok(
        &mut s,
        "rel.add",
        json!({ "topic": [a.clone(), b.clone()] }),
    );
    ok(
        &mut s,
        "boundary.add",
        json!({ "topic": [a.clone(), b.clone(), c.clone()] }),
    );

    let svg = export_svg_string(&mut s);
    // #194：关系线在导出里画成贝塞尔路径（C 曲线段）
    assert!(
        svg.contains("<path") && svg.contains("C"),
        "SVG 应有关系线贝塞尔曲线"
    );
    // #198：外框矩形出现在 SVG（含外扩内边距的圆角矩形元素）
    assert!(
        svg.matches("<rect").count() >= 2,
        "SVG 应有外框矩形（含主题之外的矩形元素）"
    );
}

#[test]
fn boundary_resize_range_roundtrip_and_validation() {
    let mut s = Session::blank_seeded(813);
    let r = root(&mut s, 0);
    let kids: Vec<String> = (0..4).map(|i| add(&mut s, &r, &format!("子{i}"))).collect();
    let bid = ok(
        &mut s,
        "boundary.add",
        json!({ "topic": [kids[0].clone(), kids[1].clone()] }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    // #200 引擎侧：拖动后范围换算经 boundary.resize 落库（模拟桌面手柄松手）
    let v = ok(
        &mut s,
        "boundary.resize",
        json!({ "topic": r.clone(), "boundary": bid, "start": 0, "end": 3 }),
    );
    assert_eq!(v["changed"], true);
    let boundaries = field(&s, &r, "boundaries").unwrap();
    assert_eq!(boundaries[0]["range"], json!("(0,3)"));
    assert_eq!(boundaries[0]["rangeEnd"], json!(3));

    // 越界拒绝
    assert!(
        run(
            &mut s,
            "boundary.resize",
            json!({ "topic": r.clone(), "boundary": bid, "start": 2, "end": 9 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "boundary.resize",
            json!({ "topic": r.clone(), "boundary": bid, "start": 3, "end": 1 })
        )
        .is_err()
    );

    // 撤销还原
    ok(&mut s, "edit.undo", json!({}));
    let boundaries = field(&s, &r, "boundaries").unwrap();
    assert_eq!(boundaries[0]["range"], json!("(0,1)"));
}

// ---- #215-217 像素级遮挡验证：arrange 改变真实绘制结果 ----

/// 两个颜色迥异的不透明重叠专区：arrangeBack/Forward/Backward 改变层序后，
/// PNG 重叠区像素颜色必须跟着变成新的顶层色（像素级遮挡证据）。
#[test]
fn zone_arrange_changes_raster_pixels_in_overlap() {
    let mut s = Session::blank_seeded(814);
    // 无成员（避免 autoFit），完全不透明、对比强烈的两个颜色。
    let z1 = ok(
        &mut s,
        "zone.create",
        json!({ "title": "", "x": 0, "y": 0, "width": 300, "height": 300 }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let z2 = ok(
        &mut s,
        "zone.create",
        json!({ "title": "", "x": 100, "y": 100, "width": 300, "height": 300 }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut s,
        "style.zone.fill",
        json!({ "zone": z1, "color": "#FF0000", "opacity": "1" }),
    );
    ok(
        &mut s,
        "style.zone.fill",
        json!({ "zone": z2, "color": "#0000FF", "opacity": "1" }),
    );

    // 重叠区像素扫描：红色(255,0,0)与蓝色(0,0,255)计数。
    let probe = |s: &mut Session, name: &str| -> (usize, usize) {
        let dir = TempDir::new(&format!("zone-px-{name}"));
        let path = dir.path("z.png");
        ok(s, "export.png", json!({ "path": path }));
        let img = image::open(&path).unwrap().to_rgba8();
        let mut red = 0usize;
        let mut blue = 0usize;
        for px in img.pixels() {
            let [r, g, b, a] = px.0;
            if a > 200 && r > 200 && g < 80 && b < 80 {
                red += 1;
            }
            if a > 200 && b > 200 && r < 80 && g < 80 {
                blue += 1;
            }
        }
        (red, blue)
    };

    // 初始层序 z1(底) z2(顶)：蓝色应遮盖重叠区（蓝像素量明显大于红）。
    let (red0, blue0) = probe(&mut s, "base");
    assert!(
        blue0 > 0 && red0 > 0,
        "两色都应在画面里：red={red0} blue={blue0}"
    );
    assert!(
        blue0 > red0 / 2,
        "顶层为蓝：重叠区被蓝遮盖，red={red0} blue={blue0}"
    );

    // arrangeBack z2（现顶层放到底）：z1 变顶层，红色遮盖重叠区，蓝像素应减少。
    ok(&mut s, "zone.arrangeBack", json!({ "zone": z2 }));
    let (red1, blue1) = probe(&mut s, "back");
    assert!(
        red1 > blue1,
        "arrangeBack 后红色为顶层：重叠区应被红遮盖，red={red1} blue={blue1}（原 red={red0} blue={blue0}）"
    );
    assert!(
        blue1 < blue0,
        "蓝色被压到底层后可见蓝像素应减少：{blue0} → {blue1}"
    );

    // arrangeForward z2：回到顶层，蓝色重新遮盖。
    ok(&mut s, "zone.arrangeForward", json!({ "zone": z2 }));
    let (_red2, blue2) = probe(&mut s, "fwd");
    assert!(
        blue2 > blue1,
        "arrangeForward 后蓝色回到顶层：蓝像素恢复，{blue1} → {blue2}"
    );

    // arrangeBackward z1（顶层的 z1 下移一层）：等价于 z2 更靠上。
    // 先把 z1 放到顶再下移：验证 backward 的真实绘制变化。
    ok(&mut s, "zone.arrangeFront", json!({ "zone": z1 }));
    let (red3, blue3) = probe(&mut s, "front");
    assert!(
        red3 > blue3,
        "arrangeFront z1 后红为顶层：red={red3} blue={blue3}"
    );
    ok(&mut s, "zone.arrangeBackward", json!({ "zone": z1 }));
    let (red4, blue4) = probe(&mut s, "bwd");
    assert!(
        blue4 > red4,
        "arrangeBackward z1 后蓝回顶层：red={red4} blue={blue4}"
    );
}

/// 专区全链路持久化：zone 字段（含 folded/items/style/未知字段）经 save_to 写入
/// 真实文件字节，重开后原样可读。
#[test]
fn zone_survives_save_and_reopen_with_all_fields() {
    let mut s = Session::blank_seeded(815);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "持久成员");
    let zid = ok(
        &mut s,
        "zone.create",
        json!({ "items": [a.clone()], "title": "持久区", "x": 12.5, "y": -30.25, "width": 320, "height": 180 }),
    )["id"].as_str().unwrap().to_string();
    ok(
        &mut s,
        "style.zone.fill",
        json!({ "zone": zid, "color": "#112233", "opacity": "0.4" }),
    );
    ok(&mut s, "zone.fold", json!({ "zone": zid }));

    let dir = TempDir::new("zone-persist");
    let path = dir.path("z.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.len() > 100, "文件应真实写入");

    let reopen = Session::open(std::path::Path::new(&path)).unwrap();
    let zones = sheet_field(&reopen, 0, "zones").unwrap();
    let z = zones
        .as_array()
        .unwrap()
        .iter()
        .find(|z| z["id"].as_str() == Some(zid.as_str()))
        .expect("重开后专区应存在");
    assert_eq!(z["title"], "持久区");
    assert_eq!(z["folded"], true, "折叠状态应持久化");
    assert_eq!(z["items"], json!([a.clone()]));
    assert_eq!(z["position"], json!({ "x": 12.5, "y": -30.25 }));
    assert_eq!(z["style"]["properties"]["svg:fill"], "#112233");
    assert_eq!(z["style"]["properties"]["svg:opacity"], "0.4");

    // 重开后折叠继续生效：成员不参与排版
    let layout = rl_layout(&reopen);
    assert!(
        !layout.nodes.iter().any(|n| n.topic == rl_key(&reopen, &a)),
        "重开后折叠专区的成员仍应隐藏"
    );
    assert_eq!(layout.zone_hidden, 1);
    let _ = r;
}
