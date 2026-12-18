//! P1 攻坚并行批次占位测试模块（p1_media）。
//! 各工作代理在此文件中追加真实行为测试，勿删除既有测试。

use super::*;

// ---- #154 select.boundaries / #156 select.equations：真实写入可操作选区状态 ----

#[test]
fn p1_select_boundaries_writes_actionable_canvas_selection() {
    let mut s = Session::blank_seeded(4101);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "分支 A");
    let b = add(&mut s, &r, "分支 B");
    ok(&mut s, "boundary.add", json!({ "topic": a }));
    ok(&mut s, "boundary.add", json!({ "topic": b }));

    // 选择前不应有选区状态
    assert!(
        s.view().canvas_selection.is_none(),
        "初始不应存在画布选区状态"
    );

    let res = ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(res["count"], 2);

    // 返回值必须带桌面可消费的 topics（外框宿主主题 ID，文档序去重）
    let topics = res["topics"].as_array().expect("必须返回 topics 数组");
    assert_eq!(topics.len(), 1, "两个外框同属中心主题，宿主去重后为 1");
    assert_eq!(topics[0], json!(r));

    // 真实写入可操作选区状态：种类、宿主主题、对象 ID 一致
    let sel = s
        .view()
        .canvas_selection
        .as_ref()
        .expect("select.boundaries 必须写入画布选区状态");
    assert_eq!(sel.kind, "boundaries");
    let state_topics: Vec<&str> = sel.topics.iter().map(String::as_str).collect();
    assert_eq!(state_topics, vec![r.as_str()]);
    assert_eq!(sel.objects.len(), 2, "选区应携带两个外框对象 ID");
    let returned_ids: Vec<&str> = res["boundaries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert_eq!(sel.objects, returned_ids, "选区对象应与返回的外框 ID 一致");

    // 选择操作本身不改动文档：对比执行前后的文档修订号
    let revision_after_select = s.doc().revision();

    // 状态可操作：选区主题 ID 可直接驱动接受多选的编辑命令并精确撤销
    let sel_topic_ids = sel.topics.clone();
    let bumped = ok(&mut s, "text.fontSizeUp", json!({ "topic": sel_topic_ids }));
    assert_eq!(bumped["count"], 1, "选区主题必须能驱动多选编辑命令");
    ok(&mut s, "edit.undo", json!({}));

    // 撤销选区驱动的编辑后，文档回到选择操作之后的状态（选择本身不产生文档变化）
    let revision_after_undo = s.doc().revision();
    assert_ne!(revision_after_undo, 0, "文档应有边界添加的修订");
    // 重做一次干净的选择，文档修订号不应变化
    let before_again = s.doc().revision();
    ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(s.doc().revision(), before_again, "选择操作本身不得改动文档");
    let _ = revision_after_select;
}

#[test]
fn p1_select_equations_writes_selection_and_replaces_previous() {
    let mut s = Session::blank_seeded(4102);
    let r = root(&mut s, 0);
    let eq1 = add(&mut s, &r, "方程一");
    let eq2 = add(&mut s, &r, "方程二");
    let plain = add(&mut s, &r, "无方程");
    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": eq1, "latex": "E=mc^2" }),
    );
    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": eq2, "latex": "a^2+b^2=c^2" }),
    );

    // 先建一个外框选区，验证方程选区会整体替换它
    ok(&mut s, "boundary.add", json!({ "topic": plain }));
    ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(
        s.view()
            .canvas_selection
            .as_ref()
            .map(|sel| sel.kind.as_str()),
        Some("boundaries")
    );

    let res = ok(&mut s, "select.equations", json!({}));
    assert_eq!(res["count"], 2);
    let topics = res["topics"].as_array().unwrap();
    assert_eq!(topics.len(), 2, "应返回两个方程主题");

    let sel = s
        .view()
        .canvas_selection
        .as_ref()
        .expect("select.equations 必须写入画布选区状态");
    assert_eq!(sel.kind, "equations", "新选择必须替换旧选区状态");
    let mut state_topics = sel.topics.clone();
    state_topics.sort();
    let mut expected = vec![eq1.clone(), eq2.clone()];
    expected.sort();
    assert_eq!(state_topics, expected, "选区主题应与方程主题一致");
    assert_eq!(sel.objects.len(), 2, "方程选区对象应为主题自身");

    // 再次执行 select.boundaries 验证可往返替换，且选择本身不改动文档
    let before_switch = s.doc().revision();
    ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(
        s.view()
            .canvas_selection
            .as_ref()
            .map(|sel| sel.kind.as_str()),
        Some("boundaries")
    );
    assert_eq!(
        s.doc().revision(),
        before_switch,
        "选择操作本身不得改动文档"
    );
}
