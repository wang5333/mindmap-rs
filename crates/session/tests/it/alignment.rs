use crate::*;

fn session_with_three() -> Session {
    from_root(
        r#"{"id":"r","title":"根","children":{"attached":[{"id":"m","title":"普通"}],"detached":[
    {"id":"a","title":"AAAA","position":{"x":-50.25,"y":-100}},
    {"id":"b","title":"B\nB","position":{"x":100,"y":20.125}},
    {"id":"c","title":"CCCCCCCCCCCCCCC\nC\nC","position":{"x":280,"y":180,"z":99}}
    ]}}"#,
    )
}

fn rects(s: &Session) -> Vec<mm_layout::Rect> {
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    let rs: Vec<_> = ["a", "b", "c"]
        .map(|id| {
            layout
                .nodes
                .iter()
                .find(|n| Some(n.topic) == s.doc().find(id))
                .unwrap()
                .rect
        })
        .into();
    assert_ne!(rs[0].w, rs[2].w);
    assert_ne!(rs[0].h, rs[2].h);
    rs
}

#[test]
fn align_left_refuses_invalid_position_and_out_of_range_result() {
    for x in [json!("未知"), json!(-10000000)] {
        let mut s = from_root(
            &json!({"id":"r","title":"根","children":{"detached":[
                {"id":"a","title":"长长长长长长长长长长长","position":{"x":x,"y":3}},
                {"id":"b","title":"B","position":{"x":42,"y":40}},
                {"id":"c","title":"长长长长长长长长长长长长长长长长长","position":{"x":81,"y":60}}
            ]}})
            .to_string(),
        );
        let before = s.doc().clone();
        assert!(run(&mut s, "topic.alignLeft", json!({"topic":["c","b","a"]})).is_err());
        assert!(s.doc().content_eq(&before));
        assert!(!s.can_undo());
    }
}
/// 通用对齐测试辅助：验证混选/单选/重复报错，多选对齐正确，undo/redo 整批还原。
fn check_alignment(
    command: &str,
    axis: &str,
    edge: fn(mm_layout::Rect) -> f32,
    target: fn(&[mm_layout::Rect]) -> f32,
) {
    let mut s = session_with_three();
    let before = s.doc().clone();
    // 混选、单选、重复均报错，文档不变
    assert!(run(&mut s, command, json!({"topic":["a","b","r"]})).is_err());
    assert!(run(&mut s, command, json!({"topic":["a"]})).is_err());
    assert!(run(&mut s, command, json!({"topic":["a","a"]})).is_err());
    assert!(s.doc().content_eq(&before));
    assert!(run(&mut s, command, json!({"topic":["a","b","m"]})).is_err());
    assert!(s.doc().content_eq(&before));
    let original = session_with_three();
    // 多选对齐

    let old = rects(&s);
    let tgt = target(&old);
    let result = ok(&mut s, command, json!({"topic":["c","a","b"]}));
    let changed = result["changed"].as_u64().unwrap();
    assert!(changed >= 2);
    let new_rects = rects(&s);
    for r in &new_rects {
        assert!((edge(*r) - tgt).abs() < 0.001);
    }
    // 非 axis 坐标数值和类型不变，z 不变
    for id in ["a", "b", "c"] {
        let pos = field(&s, id, "position").unwrap();
        let old_pos = field(&original, id, "position").unwrap();
        let other = if axis == "x" { "y" } else { "x" };
        assert_eq!(pos[other], old_pos[other]);
        assert_eq!(pos[other].is_number(), old_pos[other].is_number());
        assert_eq!(pos["z"], old_pos["z"]);
    }
    let after = s.doc().clone();
    // 重复对齐 changed=0
    let dup = ok(&mut s, command, json!({"topic":["c","a","b"]}));
    assert_eq!(dup["changed"], 0);
    // undo 整批还原
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    // redo 整批重做
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
}

#[test]
fn align_left() {
    check_alignment(
        "topic.alignLeft",
        "x",
        |r| r.x,
        |rs| rs.iter().map(|r| r.x).fold(f32::INFINITY, f32::min),
    );
}

#[test]
fn align_center() {
    check_alignment(
        "topic.alignCenter",
        "x",
        |r| r.x + r.w / 2.0,
        |rs| {
            let min_x = rs.iter().map(|r| r.x).fold(f32::MAX, f32::min);
            let max_x = rs.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
            (min_x + max_x) / 2.0
        },
    );
}

#[test]
fn align_right() {
    check_alignment(
        "topic.alignRight",
        "x",
        |r| r.right(),
        |rs| rs.iter().map(|r| r.right()).fold(f32::MIN, f32::max),
    );
}

#[test]
fn align_top() {
    check_alignment(
        "topic.alignTop",
        "y",
        |r| r.y,
        |rs| rs.iter().map(|r| r.y).fold(f32::MAX, f32::min),
    );
}

#[test]
fn align_middle() {
    check_alignment(
        "topic.alignMiddle",
        "y",
        |r| r.center_y(),
        |rs| {
            let top = rs.iter().map(|r| r.y).fold(f32::MAX, f32::min);
            let bottom = rs.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max);
            (top + bottom) / 2.0
        },
    );
}

#[test]
fn align_bottom() {
    check_alignment(
        "topic.alignBottom",
        "y",
        |r| r.bottom(),
        |rs| rs.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max),
    );
}

fn bounds<const N: usize>(s: &Session, ids: [&str; N]) -> [mm_layout::Rect; N] {
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    ids.map(|id| {
        layout
            .nodes
            .iter()
            .find(|n| Some(n.topic) == s.doc().find(id))
            .unwrap()
            .rect
    })
}

fn check_distribution(
    cmd: &str,
    axis: &str,
    start: fn(mm_layout::Rect) -> f32,
    end: fn(mm_layout::Rect) -> f32,
) {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[{"id":"m","title":"普通"}],"detached":[{"id":"a","title":"短","position":{"x":-450.25,"y":-450.25,"z":99}},
    {"id":"b","title":"两行\n第二行","position":{"x":-60,"y":-60,"z":99}},
    {"id":"c","title":"较长的第三个主题\n第二行\n第三行","position":{"x":55.5,"y":55.5,"z":99}},
    {"id":"d","title":"最后一个\n第二行\n第三行\n第四行","position":{"x":650,"y":650,"z":99}}]}}"#,
    );
    let before = s.doc().clone();
    let ids = ["a", "b", "c", "d"];
    let r0 = bounds(&s, ids);
    let original = ids.map(|id| field(&s, id, "position").unwrap());
    for selection in [
        json!(["a", "b"]),
        json!(["a", "b", "m"]),
        json!(["b", "b", "a"]),
    ] {
        assert!(run(&mut s, cmd, json!({"topic":selection})).is_err());
        assert!(s.doc().content_eq(&before));
        assert!(!s.can_undo());
    }
    let args = json!({"topic":["b","d","a","c"]});
    assert_eq!(ok(&mut s, cmd, args.clone())["changed"], 2);
    let r1 = bounds(&s, ids);
    // 首尾保持
    assert!((start(r1[0]) - start(r0[0])).abs() < 0.001);
    assert!((end(r1[3]) - end(r0[3])).abs() < 0.001);

    // 三段边间距相等
    let g1 = start(r1[1]) - end(r1[0]);
    let g2 = start(r1[2]) - end(r1[1]);
    let g3 = start(r1[3]) - end(r1[2]);
    assert!((g1 - g2).abs() < 0.001);
    assert!((g2 - g3).abs() < 0.001);

    let other = if axis == "x" { "y" } else { "x" };
    for (id, old) in ids.into_iter().zip(original) {
        let pos = field(&s, id, "position").unwrap();
        assert_eq!(pos[other], old[other]);
        assert_eq!(pos["z"], old["z"]);
    }
    let after = s.doc().clone();
    assert_eq!(ok(&mut s, cmd, args)["changed"], 0);
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
}

#[test]
fn test_distribute_h() {
    check_distribution("topic.distributeH", "x", |r| r.x, |r| r.right());
}

#[test]
fn distribute_h_overlapping() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"detached":[{"id":"a","title":"甲","position":{"x":-30,"y":0}},{"id":"b","title":"甲","position":{"x":-30,"y":0}},{"id":"c","title":"甲","position":{"x":-30,"y":0}}]}}"#,
    );

    let left = bounds(&s, ["a", "b", "c"])[0].x;

    let result = ok(
        &mut s,
        "topic.distributeH",
        json!({"topic": ["c", "b", "a"]}),
    );
    assert_eq!(result["changed"], json!(2));

    let rs = bounds(&s, ["a", "b", "c"]);

    assert!((rs[0].x - left).abs() < 0.001);

    for i in 0..rs.len() - 1 {
        assert!((rs[i].right() - rs[i + 1].x).abs() < 0.001);
    }
}

#[test]
fn test_distribute_v() {
    check_distribution("topic.distributeV", "y", |r| r.y, |r| r.bottom());
}

#[test]
fn distribute_v_rolls_back_out_of_range() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"detached":[
            {"id":"a","title":"甲","position":{"x":-30,"y":10000000}},
            {"id":"b","title":"乙","position":{"x":-30,"y":10000000}},
            {"id":"c","title":"丙\n下","position":{"x":-30,"y":10000000}}
        ]}}"#,
    );
    // 最高的丙决定上沿，甲先上移，后续主题下移越界时须撤回甲的改动。
    let before = s.doc().clone();
    assert!(run(&mut s, "topic.distributeV", json!({"topic":["c","b","a"]})).is_err());
    assert!(s.doc().content_eq(&before));
    assert!(!s.can_undo());
}

#[test]
fn test_smart_guideline_and_move_floating() {
    let mut s = session_with_three();
    let c = s.doc().find("c").unwrap();

    // 无参切换：默认开 -> 关，不脏不入栈
    assert_eq!(
        ok(&mut s, "topic.smartGuideline", json!({}))["enabled"],
        false
    );
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
    ok(&mut s, "topic.smartGuideline", json!({}));
    assert!(!s.is_dirty());

    assert!(s.view().smart_guideline);
    // 普通主题拒绝
    let m = "m";
    let r = run(
        &mut s,
        "topic.move",
        json!({"topic": m, "dx": 10, "dy": 20}),
    );
    assert!(r.is_err());

    for args in [
        json!({"topic":"c","dx":2}),
        json!({"topic":"c","parent":"r","dx":2,"dy":4}),
        json!({"topic":"c","dy":4,"dx":0,"index":1}),
    ] {
        assert!(run(&mut s, "topic.move", args).is_err());
    }
    assert!(!s.can_undo());
    // 小数位移保留
    ok(
        &mut s,
        "topic.move",
        json!({"topic": "c", "dx": 10.5, "dy": -20.3}),
    );
    let pos = &s.doc().topic(c).unwrap().extra["position"];
    assert!((pos["x"].as_f64().unwrap() - 290.5).abs() < 1e-9);
    assert!((pos["y"].as_f64().unwrap() - 159.7).abs() < 1e-9);

    assert_eq!(pos["z"], 99);
    // 越界拒绝
    let r = run(
        &mut s,
        "topic.move",
        json!({"topic": "c", "dx": 1e7, "dy": 0}),
    );
    assert!(r.is_err());

    // undo 恢复
    ok(&mut s, "edit.undo", json!({}));
    let pos = &s.doc().topic(c).unwrap().extra["position"];
    assert!((pos["x"].as_f64().unwrap() - 280.0).abs() < 1e-9);
    assert!((pos["y"].as_f64().unwrap() - 180.0).abs() < 1e-9);
}
