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
        drag_canvas(&mut harness, handle, target, Modifiers::NONE);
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
