use crate::*;

fn structure_of(s: &mut Session, topic: &str) -> Value {
    ok(s, "topic.get", json!({ "topic": topic }))["structure"].clone()
}

#[test]
fn structure_is_written_with_its_full_id_and_survives_a_save() {
    let dir = TempDir::new("structure");
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": content, "structure": "logic.right" }),
    );
    assert_eq!(structure_of(&mut s, &content), "org.xmind.ui.logic.right");
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": content, "structure": "org.xmind.ui.org-chart.down" }),
    );
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("s.xmind") }),
    );
    let mut reopened = Session::open(dir.path("s.xmind").as_ref()).unwrap();
    assert_eq!(
        structure_of(&mut reopened, &content),
        "org.xmind.ui.org-chart.down"
    );

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(structure_of(&mut s, &content), "org.xmind.ui.logic.right");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(structure_of(&mut s, &content), Value::Null);
}

#[test]
fn unknown_or_legacy_structure_names_are_refused() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    for bad in ["logic-chart.right", "ice-cream-pancake", "map.sideways", ""] {
        assert_eq!(
            run(
                &mut s,
                "structure.set",
                json!({ "topic": content, "structure": bad })
            )
            .unwrap_err()
            .code(),
            "bad-args",
            "{bad}"
        );
    }
    assert_eq!(structure_of(&mut s, &content), Value::Null);
}

#[test]
fn follow_parent_removes_the_topic_own_structure() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": content, "structure": "brace.right" }),
    );
    ok(
        &mut s,
        "structure.followParent",
        json!({ "topic": content }),
    );
    assert_eq!(structure_of(&mut s, &content), Value::Null);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(structure_of(&mut s, &content), "org.xmind.ui.brace.right");

    let central = root(&mut s, 0);
    assert_eq!(
        run(
            &mut s,
            "structure.followParent",
            json!({ "topic": central })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
}
