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
