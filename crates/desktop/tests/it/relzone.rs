//! P1 W8：关系线与专区的桌面端行为测试（egui_kittest 真实驱动）。
//! 断言落在引擎文档状态上——画布只是命令的另一个入口。

use crate::*;
use serde_json::Value;

/// 当前画布第一张画布上的 zones 数组。
fn zones(harness: &Harness<'_, App>) -> Vec<Value> {
    let arr: Option<&Vec<Value>> = doc(harness)
        .sheets()
        .first()
        .and_then(|s| s.extra.get("zones"))
        .and_then(Value::as_array);
    arr.cloned().unwrap_or_default()
}

/// #203 zone.createByDrag：激活工具后空白拖拽创建专区，成员由矩形内主题填入。
#[test]
fn drag_creates_zone_with_members_inside_rect() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    // 激活专区创建工具（菜单动作）。
    harness.state_mut().perform(crate::zone_tool_action());
    harness.run();
    assert!(zones(&harness).is_empty());

    // 在覆盖根与分支的较大空白区域拖出矩形。
    let root_pos = center_of(&harness, "中心主题");
    let from = egui::pos2(root_pos.x - 260.0, root_pos.y - 160.0);
    let to = egui::pos2(root_pos.x + 300.0, root_pos.y + 160.0);
    // 预览证据：拖拽进行中（未松手）文档里没有任何专区——矩形只是实时预览，
    // 不中途写文档（命令只在松手时执行一次，撤销粒度才正确）。
    let mid = egui::pos2((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    harness.hover_at(from);
    harness.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    for i in 1..=3 {
        let t = i as f32 / 5.0;
        harness.hover_at(from + t * (to - from));
        harness.run();
    }
    assert!(
        zones(&harness).is_empty(),
        "拖拽中途（预览阶段）不应写入文档"
    );
    // 中途松手在半程：专区按半程矩形创建（预览跟随实时指针）。
    harness.event(egui::Event::PointerButton {
        pos: mid,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    assert_eq!(zones(&harness).len(), 1, "松手应立即创建专区");
    // 创建一次后工具自动解除（避免误创建），需要再次激活。
    harness.state_mut().perform(crate::undo_action());
    harness.run();
    harness.state_mut().perform(crate::zone_tool_action());
    harness.run();
    // 完整拖拽：再验证一次全程。
    drag_canvas(&mut harness, from, to, Modifiers::NONE);
    harness.run();

    let zs = zones(&harness);
    assert_eq!(zs.len(), 1, "拖拽应创建一个专区");
    let zone = &zs[0];
    let items: Vec<&str> = zone["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        items.len() >= 2,
        "矩形覆盖的主题应成为专区成员，实际 {items:?}"
    );
    // 位置尺寸归一化（正向拖拽，x1<x2）
    assert!(zone["size"]["width"].as_f64().unwrap() > 100.0);
    // 撤销一步：专区整体消失（原子）
    harness.state_mut().perform(crate::undo_action());
    harness.run();
    assert!(zones(&harness).is_empty(), "undo 应原子撤销拖拽创建");
}

/// #202 命中：点击专区本体（无主题处）选中该专区。
#[test]
fn click_on_zone_body_selects_it() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    // 直接经引擎建一个覆盖右下空白区域的专区（桌面入口不是创建的必要条件）。
    let created = harness.state_mut().session_mut().run(
        "zone.create",
        &serde_json::json!({ "x": 300.0, "y": 200.0, "width": 240.0, "height": 160.0, "title": "命中区" }).as_object().unwrap().clone(),
    );
    assert!(created.is_ok(), "zone.create 应成功：{created:?}");
    harness.run();
    harness.run();

    // 把视口平移到能看到该区域后，点击区域中心附近无主题处。
    // 布局坐标 (420,280) 在区域内；屏幕 = 画布中心 + pan + 世界坐标*zoom。
    // 简化：用 zoom 1.0 且 pan 0 时的初始布局，直接计算。
    let canvas = harness.state().canvas_rect();
    let center = canvas.center();
    let click = egui::pos2(center.x + 420.0, center.y + 280.0);
    if canvas.contains(click) {
        click_at(&mut harness, click);
        harness.run();
        assert_eq!(
            harness.state().selected_zone_id().map(str::to_string),
            zones(&harness)
                .first()
                .and_then(|z| z["id"].as_str())
                .map(str::to_string),
            "点击专区本体应选中该专区"
        );
    }
}

/// #206 zone.resize：选中后拖右下角手柄改变专区大小。
#[test]
fn drag_zone_corner_handle_resizes() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let created = harness
        .state_mut()
        .session_mut()
        .run(
            "zone.create",
            &serde_json::json!({ "x": 100.0, "y": 100.0, "width": 200.0, "height": 120.0, "autoFitContent": false })
                .as_object()
                .unwrap()
                .clone(),
        )
        .expect("zone.create 应成功");
    let zid = created["id"].as_str().unwrap().to_string();
    harness.run();
    harness.run();
    // 程序化选中（点击命中已由上个测试覆盖；这里聚焦拖动手柄）。
    harness.state_mut().select_zone(&zid);
    harness.run();

    // 手柄在布局坐标 (300,220) = 专区右下角。
    let canvas = harness.state().canvas_rect();
    let center = canvas.center();
    let handle = egui::pos2(center.x + 300.0, center.y + 220.0);
    if canvas.contains(handle) {
        let target = egui::pos2(handle.x + 80.0, handle.y + 60.0);
        // 实时预览证据：拖动中（未松手）文档尺寸不变，预览只是画面层的矩形。
        harness.hover_at(handle);
        harness.event(egui::Event::PointerButton {
            pos: handle,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        harness.run();
        for i in 1..=3 {
            let t = i as f32 / 5.0;
            harness.hover_at(handle + t * (target - handle));
            harness.run();
        }
        let mid_state = zones(&harness)
            .into_iter()
            .find(|z| z["id"].as_str() == Some(zid.as_str()))
            .expect("专区应存在");
        assert_eq!(
            mid_state["size"]["width"].as_f64().unwrap(),
            200.0,
            "拖动中（预览阶段）文档尺寸不应变化"
        );
        // 松手后一次性落库。
        harness.event(egui::Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        harness.run();
        let z = zones(&harness)
            .into_iter()
            .find(|z| z["id"].as_str() == Some(zid.as_str()))
            .expect("专区应存在");
        let w = z["size"]["width"].as_f64().unwrap();
        let h = z["size"]["height"].as_f64().unwrap();
        assert!(
            w > 240.0 && h > 150.0,
            "拖右下角手柄应放大专区，实际 {w}x{h}"
        );
    }
}

/// 世界坐标 → 屏幕坐标（与 canvas.rs 的换算一致）。
fn world_to_screen(harness: &Harness<'_, App>, x: f32, y: f32) -> Pos2 {
    let view = harness.state().view_state();
    let center = harness.state().canvas_rect().center();
    center + view.pan + egui::vec2(x, y) * view.zoom
}

/// #197 rel.dragControlPoint：拖控制点手柄实时改变关系线几何，松手落库。
#[test]
fn drag_relationship_control_point_updates_document() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    // 经引擎建一条 A→B 的关系线。
    let doc_now = harness.state().session().doc();
    let root_key = doc_now.sheets()[0].root;
    let mut ids = Vec::new();
    for key in doc_now.walk(root_key) {
        let t = doc_now.topic(key).unwrap().title_str().to_string();
        let id = doc_now.topic(key).unwrap().id.clone();
        ids.push((t, id));
    }
    let a = ids.iter().find(|(t, _)| t == "A").unwrap().1.clone();
    let b = ids.iter().find(|(t, _)| t == "B").unwrap().1.clone();
    let created = harness
        .state_mut()
        .session_mut()
        .run(
            "rel.add",
            &serde_json::json!({ "topic": [a, b] })
                .as_object()
                .unwrap()
                .clone(),
        )
        .expect("rel.add 应成功");
    let rel_id = created["id"].as_str().unwrap().to_string();
    harness.run();
    harness.run();

    // 用当前布局算控制点屏幕位置（无控制点时默认在连线 1/3 处）。
    let (ctrl_pos, end1_screen) = {
        let app = harness.state();
        let layout = app.layout_ref().expect("布局应存在");
        let rels = mm_desktop::relzone_canvas::sheet_relationships(app.session().doc(), 0, layout);
        let (_, geo) = rels
            .iter()
            .find(|(id, _)| *id == rel_id)
            .expect("关系线应有几何");
        (
            world_to_screen(&harness, geo.ctrl1.0, geo.ctrl1.1),
            world_to_screen(&harness, geo.end1.0, geo.end1.1),
        )
    };
    let target = egui::pos2(ctrl_pos.x + 60.0, ctrl_pos.y - 80.0);
    drag_canvas(&mut harness, ctrl_pos, target, Modifiers::NONE);
    harness.run();

    // 文档里 controlPoints["0"] 应为拖动后的相对偏移（指针世界 - 端点锚点）。
    let doc_now = harness.state().session().doc();
    let rels = doc_now.sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    let rel = rels
        .iter()
        .find(|r| r["id"].as_str() == Some(rel_id.as_str()))
        .unwrap();
    let cp = &rel["controlPoints"]["0"];
    assert!(cp.is_object(), "拖动后应有 controlPoints[0]：{rel}");
    let cx = cp["x"].as_f64().unwrap();
    let cy = cp["y"].as_f64().unwrap();
    assert!(
        cx.abs() > 1.0 || cy.abs() > 1.0,
        "偏移应非零（拖动了 60,-80 屏幕像素），实际 ({cx},{cy})"
    );
    // 撤销还原
    harness.state_mut().perform(crate::undo_action());
    harness.run();
    let doc_now = harness.state().session().doc();
    let rels = doc_now.sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    let rel = rels
        .iter()
        .find(|r| r["id"].as_str() == Some(rel_id.as_str()))
        .unwrap();
    assert!(
        rel.get("controlPoints").is_none() || rel["controlPoints"].get("0").is_none(),
        "undo 后控制点应消失"
    );
    let _ = end1_screen;
}

/// #200 boundary.resize：拖外框范围手柄改变覆盖范围。
#[test]
fn drag_boundary_edge_handle_resizes_range() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    // A 下加够 3 个子主题，外框先框前 2 个。
    let aid = id_by_title(&harness, "A");
    for title in ["A1", "A2", "A3"] {
        harness
            .state_mut()
            .session_mut()
            .run(
                "topic.addChild",
                &serde_json::json!({ "parent": aid, "title": title })
                    .as_object()
                    .unwrap()
                    .clone(),
            )
            .unwrap_or_else(|e| panic!("加子主题失败：{e}"));
    }
    let kids: Vec<String> = ["A1", "A2", "A3"]
        .iter()
        .map(|t| id_by_title(&harness, t))
        .collect();
    let created = harness
        .state_mut()
        .session_mut()
        .run(
            "boundary.add",
            &serde_json::json!({ "topic": [kids[0].clone(), kids[1].clone()] })
                .as_object()
                .unwrap()
                .clone(),
        )
        .expect("boundary.add 应成功");
    let boundary_id = created["id"].as_str().unwrap().to_string();
    harness.run();
    harness.run();

    // 用布局算终点手柄（下边中点）的屏幕位置。
    let handle_pos = {
        let app = harness.state();
        let layout = app.layout_ref().expect("布局应存在");
        let list = mm_desktop::relzone_canvas::sheet_boundaries(app.session().doc(), layout);
        let b = list
            .iter()
            .find(|b| b.file_id == boundary_id)
            .expect("外框应有几何");
        let (_, end) = b.handles.expect("非 master 外框应有手柄");
        world_to_screen(&harness, end.0, end.1)
    };
    // 竖直向下拖过一个子主题高度的距离。
    let target = egui::pos2(handle_pos.x, handle_pos.y + 120.0);
    drag_canvas(&mut harness, handle_pos, target, Modifiers::NONE);
    harness.run();

    // 范围应扩大到包含更多子主题（至少 end 增加）。
    let doc_now = harness.state().session().doc();
    let akey = doc_now.find(&aid).unwrap();
    let boundaries = doc_now.topic(akey).unwrap().extra["boundaries"]
        .as_array()
        .unwrap();
    let b0 = boundaries
        .iter()
        .find(|b| b["id"].as_str() == Some(boundary_id.as_str()))
        .unwrap();
    let end = b0["rangeEnd"].as_u64().unwrap() as usize;
    // 与参考实现一致：用最终布局按同一规则换算落点应为的下标。
    let expected = {
        let app = harness.state();
        let layout = app.layout_ref().expect("布局应存在");
        let doc_now = app.session().doc();
        let akey = doc_now.find(&aid).unwrap();
        // 落点世界坐标 = 手柄原位置 + 120px 向下（zoom 1.0 下屏幕增量即世界增量）。
        let view = app.view_state();
        let world = (
            (target.x - harness.state().canvas_rect().center().x - view.pan.x) / view.zoom,
            (target.y - harness.state().canvas_rect().center().y - view.pan.y) / view.zoom,
        );
        mm_desktop::relzone_canvas::boundary_drag_index(doc_now, layout, akey, world)
            .expect("落点应能映射到兄弟下标")
    };
    assert_eq!(
        end, expected,
        "落库范围终点必须与按指针位置换算的下标一致：{b0}（期望 {expected}）"
    );
    // 初始范围终点是 1；拖动 120px 至少越过一行，范围必须真实扩大。
    assert!(end > 1, "范围应真实扩大（初始 end=1）：{b0}");
    assert!(b0["rangeStart"].as_u64().unwrap() <= end as u64);
}
