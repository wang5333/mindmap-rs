use crate::*;

#[test]
fn add_parent_takes_the_place_of_the_topic_and_undoes_in_one_step() {
    let mut s = launch_plan();
    let script = id(&mut s, "讲稿");
    let new = ok(
        &mut s,
        "topic.addParent",
        json!({ "topic": script, "title": "文稿" }),
    );
    assert_eq!(
        tree(&mut s, 0),
        "发布会\n  内容\n    文稿\n      讲稿\n        第二版\n    演示\n  场地\n    投影\n  确认"
    );
    assert_eq!(id(&mut s, "文稿"), new["id"].as_str().unwrap());
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), PLAN_SHEET_1);

    let central = root(&mut s, 0);
    assert_eq!(
        run(&mut s, "topic.addParent", json!({ "topic": central }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
}

#[test]
fn add_parent_is_refused_under_a_parent_whose_child_order_is_locked() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let projector = id(&mut s, "投影");
    assert_eq!(
        run(&mut s, "topic.addParent", json!({ "topic": projector }))
            .unwrap_err()
            .code(),
        "refused"
    );
    assert!(!s.is_dirty());
}

#[test]
fn duplicate_copies_the_subtree_with_its_fields_and_fresh_ids() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let content = id(&mut s, "内容");
    let copy = ok(&mut s, "edit.duplicate", json!({ "topic": content }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(copy, content);
    let outline = ok(&mut s, "doc.outline", json!({}));
    let titles: Vec<&str> = outline
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["title"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        &titles[..7],
        ["发布会", "内容", "讲稿", "第二版", "演示", "内容", "讲稿"]
    );
    // 标记、备注、折叠都复制；指向子树外的主题链接保持原目标。
    assert_eq!(field(&s, &copy, "markers"), field(&s, &content, "markers"));
    assert_eq!(field(&s, &copy, "notes"), field(&s, &content, "notes"));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": copy }))["folded"],
        true
    );
    let copied_script = ok(&mut s, "topic.get", json!({ "topic": copy }))["children"][0]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(field(&s, &copied_script, "href"), Some(json!("xmind:#b1")));

    // 副本里的主题没有被别处引用，可以删除；原主题仍受保护。
    let copied_demo = ok(&mut s, "topic.get", json!({ "topic": copy }))["children"][1]
        .as_str()
        .unwrap()
        .to_string();
    ok(&mut s, "topic.delete", json!({ "topic": copied_demo }));
    ok(&mut s, "edit.undo", json!({}));

    let dir = TempDir::new("duplicate");
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("dup.xmind") }),
    );
    let reopened = Session::open(dir.path("dup.xmind").as_ref()).unwrap();
    assert_eq!(reopened.doc().live_count(), s.doc().live_count());

    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().find(&copy).is_none());
}

#[test]
fn duplicate_refuses_subtrees_with_summaries_or_boundaries() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let venue = id(&mut s, "场地");
    assert_eq!(
        run(&mut s, "edit.duplicate", json!({ "topic": venue }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
    let central = root(&mut s, 0);
    assert!(run(&mut s, "edit.duplicate", json!({ "topic": central })).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn duplicate_points_links_inside_the_copy_at_the_copy() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"p","title":"甲","children":{"attached":[
              {"id":"q","title":"乙","href":"xmind:#p"}]}}]}}"#,
    );
    let copy = ok(&mut s, "edit.duplicate", json!({ "topic": "p" }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let inner = ok(&mut s, "topic.get", json!({ "topic": copy }))["children"][0]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        field(&s, &inner, "href"),
        Some(json!(format!("xmind:#{copy}")))
    );
    assert_eq!(field(&s, "q", "href"), Some(json!("xmind:#p")));
}

#[test]
fn copy_leaves_strings_that_merely_equal_a_topic_id_alone() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"abc","title":"甲","labels":["abc"],"notes":{"plain":{"content":"abc"}},
             "custom":"abc","customNested":{"list":["abc",{"deep":"abc"}]},"href":"xmind:#abc"}]}}"#,
    );
    let cut = ok(&mut s, "edit.cut", json!({ "topic": "abc" }));
    assert_eq!(cut["roots"], json!(["abc"]));
    let pasted = ok(&mut s, "edit.paste", json!({ "topic": "r" }));
    let new = pasted["ids"][0].as_str().unwrap().to_string();
    assert_ne!(new, "abc");

    assert_eq!(field(&s, &new, "labels"), Some(json!(["abc"])));
    assert_eq!(
        field(&s, &new, "notes"),
        Some(json!({"plain": {"content": "abc"}}))
    );
    assert_eq!(field(&s, &new, "custom"), Some(json!("abc")));
    assert_eq!(
        field(&s, &new, "customNested"),
        Some(json!({"list": ["abc", {"deep": "abc"}]}))
    );
    // 真正的引用（xmind:# 主题链接）仍然指向改名后的新 ID。
    assert_eq!(
        field(&s, &new, "href"),
        Some(json!(format!("xmind:#{new}")))
    );
}

#[test]
fn duplicate_renames_task_dependency_ids_inside_the_copy() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"p","title":"组","children":{"attached":[
              {"id":"a","title":"前置"},
              {"id":"b","title":"后置","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"todo","dependencies":[{"type":"FS","id":"a"}]}}],
               "custom":{"id":"a"}}]}}]}}"#,
    );
    let copy = ok(&mut s, "edit.duplicate", json!({ "topic": "p" }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let children = ok(&mut s, "topic.get", json!({ "topic": copy }))["children"]
        .as_array()
        .unwrap()
        .clone();
    let new_a = children[0].as_str().unwrap().to_string();
    let new_b = children[1].as_str().unwrap().to_string();
    assert_ne!(new_a, "a");
    let extensions = field(&s, &new_b, "extensions").unwrap();
    assert_eq!(
        extensions[0]["content"]["dependencies"][0]["id"],
        json!(new_a)
    );
    assert_eq!(
        field(&s, &new_b, "custom"),
        Some(json!({"id": "a"})),
        "未知字段里和 ID 相同的普通字符串不改"
    );
    assert_eq!(
        field(&s, "b", "extensions").unwrap()[0]["content"]["dependencies"][0]["id"],
        json!("a"),
        "原主题的依赖不变"
    );
}

#[test]
fn delete_single_topic_lifts_its_children_into_its_place() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    assert_eq!(
        ok(
            &mut s,
            "edit.deleteSingleTopic",
            json!({ "topic": content })
        )["liftedChildren"],
        2
    );
    assert_eq!(
        tree(&mut s, 0),
        "发布会\n  讲稿\n    第二版\n  演示\n  场地\n    投影\n  确认"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), PLAN_SHEET_1);
}

#[test]
fn arrange_commands_move_a_free_topic_in_the_layer_order() {
    let mut s = from_content(
        r#"[{"id":"s","class":"sheet","rootTopic":{"id":"r","title":"根","children":{"attached":[],
            "detached":[{"id":"a","title":"甲","position":{"x":1,"y":2}},
                        {"id":"b","title":"乙","position":{"x":3,"y":4}},
                        {"id":"c","title":"丙","position":{"x":5,"y":6}}]}},
          "arrangeableLayerOrder":["r","a","b","c"]}]"#,
    );
    let order = |s: &Session| sheet_field(s, 0, "arrangeableLayerOrder").unwrap();
    assert_eq!(order(&s), json!(["r", "a", "b", "c"]));

    assert_eq!(
        ok(&mut s, "topic.arrangeFront", json!({"topic": "a"}))["index"],
        3
    );
    assert_eq!(order(&s), json!(["r", "b", "c", "a"]));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(order(&s), json!(["r", "a", "b", "c"]));

    assert_eq!(
        ok(&mut s, "topic.arrangeBack", json!({"topic": "c"}))["index"],
        0
    );
    assert_eq!(order(&s), json!(["c", "r", "a", "b"]));
    assert_eq!(
        ok(&mut s, "topic.arrangeForward", json!({"topic": "c"}))["index"],
        1
    );
    assert_eq!(order(&s), json!(["r", "c", "a", "b"]));
    assert_eq!(
        ok(&mut s, "topic.arrangeBackward", json!({"topic": "a"}))["index"],
        1
    );
    assert_eq!(order(&s), json!(["r", "a", "c", "b"]));

    // 已在顶端再「置于顶层」不产生修改。
    let before = s.doc().clone();
    let noop = ok(&mut s, "topic.arrangeFront", json!({"topic": "b"}));
    assert_eq!(noop["moved"], false);
    assert!(s.doc().content_eq(&before));
}

#[test]
fn arrange_commands_refuse_non_free_topics() {
    let mut s = launch_plan();
    let root_id = root(&mut s, 0);
    let before = s.doc().clone();
    for id in [
        "topic.arrangeFront",
        "topic.arrangeBack",
        "topic.arrangeForward",
        "topic.arrangeBackward",
    ] {
        assert_eq!(
            run(&mut s, id, json!({"topic": root_id}))
                .unwrap_err()
                .code(),
            "bad-args"
        );
    }
    assert!(s.doc().content_eq(&before));
}

#[test]
fn new_sheet_from_topic_copies_the_subtree_to_a_new_sheet() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"甲","children":{"attached":[{"id":"a1","title":"甲一"}]}},
            {"id":"b","title":"乙"}]}}"#,
    );
    let before = s.doc().clone();
    let created = ok(&mut s, "topic.newSheetFromTopic", json!({"topic": "a"}));
    assert_eq!(s.doc().sheets().len(), 2);
    assert_eq!(created["sheetIndex"], 1);
    assert_eq!(created["id"], s.doc().sheets()[1].id.as_str());
    let new_root = created["rootTopic"].as_str().unwrap().to_string();
    assert_ne!(new_root, "a");
    assert_eq!(s.doc().sheets()[1].title.as_deref(), Some("甲"));
    assert_eq!(tree(&mut s, 1), "甲\n  甲一");
    assert_eq!(tree(&mut s, 0), "根\n  甲\n    甲一\n  乙", "原画布不变");

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(tree(&mut s, 1), "甲\n  甲一");

    // title 可以覆盖新画布的名称。
    let named = ok(
        &mut s,
        "topic.newSheetFromTopic",
        json!({"topic": "b", "title": "乙页"}),
    );
    assert_eq!(
        s.doc().sheets()[named["sheetIndex"].as_u64().unwrap() as usize]
            .title
            .as_deref(),
        Some("乙页")
    );
}

#[test]
fn add_summary_creates_a_summary_topic_and_range_entry() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"甲"},{"id":"b","title":"乙"},{"id":"c","title":"丙"}]}}"#,
    );
    let before = s.doc().clone();
    let created = ok(
        &mut s,
        "topic.addSummary",
        json!({"topic": "r", "start": 1, "end": 2}),
    );
    let sid = created["id"].as_str().unwrap().to_string();
    let entry_id = created["summaryId"].as_str().unwrap().to_string();
    assert_eq!(created["rangeStart"], 1);
    assert_eq!(created["rangeEnd"], 2);
    assert_eq!(
        field(&s, "r", "summaries"),
        Some(json!([{"id": entry_id, "range": "(1,2)", "topicId": sid}]))
    );
    let info = ok(&mut s, "topic.get", json!({"topic": sid}));
    assert_eq!(info["title"], "概要");
    assert_eq!(info["kind"], "summary");
    assert_eq!(info["parent"], "r");
    assert_eq!(field(&s, &sid, "titleUnedited"), Some(json!(true)));
    assert_eq!(
        ok(&mut s, "topic.get", json!({"topic": "r"}))["childOrderLocked"],
        true
    );
    // 子主题顺序被锁住：不能移动，概要范围不会错位。
    assert!(run(&mut s, "topic.moveDown", json!({"topic": "a"})).is_err());
    // 新概要可以立刻调整范围。
    assert_eq!(
        ok(
            &mut s,
            "summary.resize",
            json!({"topic": sid, "start": 0, "end": 1})
        )["changed"],
        true
    );
    assert_eq!(
        field(&s, "r", "summaries").unwrap()[0]["range"],
        json!("(0,1)")
    );

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, "r", "summaries").unwrap()[0]["range"],
        json!("(1,2)")
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        field(&s, "r", "summaries").unwrap()[0]["range"],
        json!("(0,1)")
    );
}

#[test]
fn add_summary_defaults_to_all_children_and_refuses_bad_ranges() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"甲"},{"id":"b","title":"乙"},{"id":"c","title":"丙"}]}}"#,
    );
    let created = ok(&mut s, "topic.addSummary", json!({"topic": "r"}));
    assert_eq!(created["rangeStart"], 0);
    assert_eq!(created["rangeEnd"], 2);
    assert_eq!(
        field(&s, "r", "summaries").unwrap()[0]["range"],
        json!("(0,2)")
    );
    assert!(run(&mut s, "topic.addSummary", json!({"topic": "a"})).is_err());
    assert!(
        run(
            &mut s,
            "topic.addSummary",
            json!({"topic": "r", "start": 2, "end": 1})
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "topic.addSummary",
            json!({"topic": "r", "start": 0, "end": 3})
        )
        .is_err()
    );
}

#[test]
fn rich_text_sets_styled_title_runs_and_undoes() {
    let mut s = from_root(r#"{"id":"r","children":{"attached":[{"id":"t","title":"粗体常规"}]}}"#);
    let before = s.doc().clone();
    let runs = json!([
        {"text": "粗体", "fo:font-weight": "bold"},
        {"text": "常规", "fo:font-style": "italic", "fo:color": "#ff0000"}
    ]);
    assert_eq!(
        ok(
            &mut s,
            "topic.richText",
            json!({"topic": "t", "runs": runs})
        )["changed"],
        true
    );
    assert_eq!(field(&s, "t", "attributedTitle"), Some(runs));
    assert_eq!(
        ok(&mut s, "topic.get", json!({"topic": "t"}))["title"],
        "粗体常规"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    assert!(field(&s, "t", "attributedTitle").is_some());

    // 单段纯文本等于标题时按文件约定省略 attributedTitle（docs/format/02 §2）。
    ok(
        &mut s,
        "topic.richText",
        json!({"topic": "t", "runs": [{"text": "粗体常规"}]}),
    );
    assert_eq!(field(&s, "t", "attributedTitle"), None);
    // 空 runs 清除富文本。
    ok(
        &mut s,
        "topic.richText",
        json!({"topic": "t", "runs": [
            {"text": "粗体", "fo:font-weight": "bold"}, {"text": "常规"}]}),
    );
    ok(&mut s, "topic.richText", json!({"topic": "t", "runs": []}));
    assert_eq!(field(&s, "t", "attributedTitle"), None);
}

#[test]
fn rich_text_rejects_unknown_shape_without_changing_the_document() {
    let mut s = from_root(r#"{"id":"r","children":{"attached":[{"id":"t","title":"标题"}]}}"#);
    let before = s.doc().clone();
    for bad in [
        json!({"topic": "t", "runs": "粗体"}),
        json!({"topic": "t", "runs": [{"fo:font-weight": "bold"}]}),
        json!({"topic": "t", "runs": [{"text": "标题", "color": "red"}]}),
        json!({"topic": "t", "runs": [{"text": "标题", "fo:color": 3}]}),
        json!({"topic": "t"}),
    ] {
        assert!(run(&mut s, "topic.richText", bad).is_err());
    }
    assert!(s.doc().content_eq(&before));
    assert!(!s.can_undo());
}

#[test]
fn delete_single_topic_is_refused_when_the_topic_is_referenced() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let before = tree(&mut s, 0);
    let demo = id(&mut s, "演示");
    let refused = run(&mut s, "edit.deleteSingleTopic", json!({ "topic": demo }));
    assert_eq!(refused.unwrap_err().code(), "refused");
    assert_eq!(tree(&mut s, 0), before);
    assert!(!s.is_dirty());
}

#[test]
fn delete_single_topic_rolls_back_lifted_children_when_detach_is_refused() {
    let mut s = from_content(
        r#"[{"id":"s","class":"sheet","rootTopic":{"id":"r","class":"topic","title":"根",
            "children":{"attached":[{"id":"p","title":"甲","children":{"attached":[
              {"id":"x","title":"一"},{"id":"y","title":"二"}]}},{"id":"z","title":"丙"}]}},
            "relationships":[{"id":"rel","end1Id":"p","end2Id":"z"}]}]"#,
    );
    let before = tree(&mut s, 0);
    assert_eq!(
        run(&mut s, "edit.deleteSingleTopic", json!({ "topic": "p" }))
            .unwrap_err()
            .code(),
        "refused"
    );
    assert_eq!(tree(&mut s, 0), before);
    assert!(!s.can_undo());
}

#[test]
fn clear_text_empties_the_title_and_drops_the_rich_title() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"t","title":"粗体","attributedTitle":[{"text":"粗体","fo:font-weight":"bold"}],"labels":["留着"]}]}}"#,
    );
    ok(&mut s, "edit.clearText", json!({ "topic": "t" }));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": "t" }))["title"],
        ""
    );
    assert_eq!(field(&s, "t", "attributedTitle"), None);
    assert_eq!(field(&s, "t", "labels"), Some(json!(["留着"])));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": "t" }))["title"],
        "粗体"
    );
    assert!(field(&s, "t", "attributedTitle").is_some());
}

#[test]
fn siblings_move_up_down_first_and_last() {
    let mut s = Session::blank_seeded(11);
    let r = root(&mut s, 0);
    let ids: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|t| add(&mut s, &r, t))
        .collect();
    let order = |s: &mut Session| {
        tree(s, 0)
            .replace("中心主题\n", "")
            .replace(['\n', ' '], "")
    };

    ok(&mut s, "topic.moveUp", json!({ "topic": ids[2] }));
    assert_eq!(order(&mut s), "acbd");
    ok(&mut s, "topic.moveDown", json!({ "topic": ids[0] }));
    assert_eq!(order(&mut s), "cabd");
    ok(&mut s, "topic.moveToLast", json!({ "topic": ids[2] }));
    assert_eq!(order(&mut s), "abdc");
    ok(&mut s, "topic.moveToFirst", json!({ "topic": ids[3] }));
    assert_eq!(order(&mut s), "dabc");

    // 已经在头尾时不动，也不进撤销历史。
    let first = ok(&mut s, "topic.moveUp", json!({ "topic": ids[3] }));
    assert_eq!(first["moved"], false);
    assert_eq!(
        ok(&mut s, "topic.moveDown", json!({ "topic": ids[2] }))["moved"],
        false
    );
    assert_eq!(ok(&mut s, "edit.undo", json!({}))["undone"], "移至最前");
    assert_eq!(order(&mut s), "abdc");
}

#[test]
fn reordering_refuses_floating_topics_and_locked_parents() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let floating = id(&mut s, "自由主题");
    assert_eq!(
        run(&mut s, "topic.moveUp", json!({ "topic": floating }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"p","title":"甲","boundaries":[{"id":"b","range":"(0,0)"}],
             "children":{"attached":[{"id":"x","title":"一"},{"id":"y","title":"二"}]}}]}}"#,
    );
    assert_eq!(
        run(&mut s, "topic.moveToLast", json!({ "topic": "x" }))
            .unwrap_err()
            .code(),
        "refused"
    );
    assert!(!s.is_dirty());
}

#[test]
fn indent_and_outdent_change_the_level_like_an_outliner() {
    let mut s = Session::blank_seeded(12);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "a");
    let b = add(&mut s, &r, "b");
    add(&mut s, &r, "c");
    ok(
        &mut s,
        "topic.setFolded",
        json!({ "topic": a, "folded": true }),
    );
    add(&mut s, &a, "a1");
    ok(
        &mut s,
        "topic.setFolded",
        json!({ "topic": a, "folded": true }),
    );

    ok(&mut s, "outline.indent", json!({ "topic": b }));
    assert_eq!(tree(&mut s, 0), "中心主题\n  a\n    a1\n    b\n  c");
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": a }))["folded"],
        false,
        "缩进到折叠的主题下时展开它"
    );
    ok(&mut s, "outline.outdent", json!({ "topic": b }));
    assert_eq!(tree(&mut s, 0), "中心主题\n  a\n    a1\n  b\n  c");

    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": a }))["folded"],
        true
    );
    assert_eq!(tree(&mut s, 0), "中心主题\n  a\n    a1\n  b\n  c");

    assert_eq!(
        run(&mut s, "outline.indent", json!({ "topic": a }))
            .unwrap_err()
            .code(),
        "bad-args",
        "第一个主题前面没有可以挂靠的主题"
    );
    assert_eq!(
        run(&mut s, "outline.outdent", json!({ "topic": b }))
            .unwrap_err()
            .code(),
        "bad-args",
        "主分支不能再减少缩进"
    );
}

#[test]
fn fold_all_sub_branches_toggles_every_branch_below_the_start() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    let script = id(&mut s, "讲稿");
    let venue = id(&mut s, "场地");
    let r = root(&mut s, 0);
    let folded =
        |s: &mut Session, t: &str| ok(s, "topic.get", json!({ "topic": t }))["folded"].clone();

    assert_eq!(ok(&mut s, "view.toggleFoldAll", json!({}))["folded"], true);
    for t in [&content, &script, &venue] {
        assert_eq!(folded(&mut s, t), true);
    }
    assert_eq!(folded(&mut s, &r), false, "起点自己不折叠");

    assert_eq!(ok(&mut s, "view.toggleFoldAll", json!({}))["folded"], false);
    assert_eq!(folded(&mut s, &script), false);

    ok(
        &mut s,
        "view.toggleFoldAll",
        json!({ "topic": content, "folded": true }),
    );
    assert_eq!(folded(&mut s, &script), true);
    assert_eq!(folded(&mut s, &venue), false, "只影响起点下面");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(folded(&mut s, &script), false);
}

#[test]
fn fold_to_level_shows_exactly_that_many_levels() {
    let mut s = launch_plan();
    let (content, script, venue) = (id(&mut s, "内容"), id(&mut s, "讲稿"), id(&mut s, "场地"));
    let folded =
        |s: &mut Session, t: &str| ok(s, "topic.get", json!({ "topic": t }))["folded"].clone();

    ok(&mut s, "view.foldToLevel", json!({ "level": 1 }));
    assert_eq!(folded(&mut s, &content), true);
    assert_eq!(folded(&mut s, &venue), true);
    ok(&mut s, "view.foldToLevel", json!({ "level": 2 }));
    assert_eq!(folded(&mut s, &content), false);
    assert_eq!(folded(&mut s, &script), true);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(folded(&mut s, &content), true);
    assert_eq!(folded(&mut s, &script), false);

    for level in [0, 10] {
        assert_eq!(
            run(&mut s, "view.foldToLevel", json!({ "level": level }))
                .unwrap_err()
                .code(),
            "bad-args"
        );
    }
}

#[test]
fn width_is_set_and_cleared_without_touching_other_fields() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let content = id(&mut s, "内容");
    ok(
        &mut s,
        "topic.width",
        json!({ "topic": content, "width": 240 }),
    );
    assert_eq!(field(&s, &content, "customWidth"), Some(json!(240)));
    assert!(field(&s, &content, "notes").is_some());
    ok(&mut s, "topic.width", json!({ "topic": content }));
    assert_eq!(field(&s, &content, "customWidth"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &content, "customWidth"), Some(json!(240)));
    assert_eq!(
        run(
            &mut s,
            "topic.width",
            json!({ "topic": content, "width": 0 })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
}

#[test]
fn reset_position_drops_a_dragged_offset_but_not_a_floating_position() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{
            "attached":[{"id":"m","title":"拖过","position":{"x":-200,"y":30}}],
            "detached":[{"id":"f","title":"自由","position":{"x":1,"y":2}}]}}"#,
    );
    ok(&mut s, "topic.resetPosition", json!({ "topic": "m" }));
    assert_eq!(field(&s, "m", "position"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, "m", "position"),
        Some(json!({"x": -200, "y": 30}))
    );
    assert_eq!(
        run(&mut s, "topic.resetPosition", json!({ "topic": "f" }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
}

#[test]
fn callouts_are_aux_topics_in_selection_order_and_undo_together() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{
        "attached":[{"id":"a","title":"甲","branch":"folded"}],
        "detached":[{"id":"d","title":"自由","unknown":{"v":1}}]
    }}"#,
    );
    let before = s.doc().clone();
    let result = ok(&mut s, "topic.addCallout", json!({"topic":["d","r","a"]}));
    let ids = result["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 3);
    for (id, parent) in ids.iter().zip(["d", "r", "a"]) {
        let topic = ok(&mut s, "topic.get", json!({"topic":id}));
        assert_eq!(topic["kind"], "callout");
        assert_eq!(topic["parent"], parent);
        assert_eq!(topic["title"], "标注");
        assert_eq!(
            field(&s, id.as_str().unwrap(), "titleUnedited"),
            Some(json!(true))
        );
    }
    let root = ok(&mut s, "topic.get", json!({"topic":"r"}));
    assert_eq!(root["children"], json!(["a"]));
    assert_eq!(
        root["other"],
        json!([
            {"kind":"detached","topics":["d"]},
            {"kind":"callout","topics":[ids[1]]}
        ])
    );
    let after = s.doc().clone();
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    assert!(!s.can_undo());
    assert!(
        ids.iter()
            .all(|id| s.doc().find(id.as_str().unwrap()).is_none())
    );
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
    s.doc().check().unwrap();

    let dir = TempDir::new("callouts");
    let path = dir.path("added.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(path.as_ref()).unwrap();
    assert!(reopened.doc().content_eq(&after));
    assert_eq!(field(&reopened, "d", "unknown"), Some(json!({"v":1})));
}

#[test]
fn callout_title_editing_clears_the_default_flag_and_undo_restores_it() {
    let mut s = Session::blank_seeded(4);
    let central = root(&mut s, 0);
    let result = ok(&mut s, "topic.addCallout", json!({"topic":central}));
    let id = result["ids"][0].as_str().unwrap();
    for (cmd, args) in [
        ("topic.setTitle", json!({"topic":id,"title":"补充说明"})),
        ("edit.clearText", json!({"topic":id})),
    ] {
        ok(&mut s, cmd, args);
        assert_eq!(field(&s, id, "titleUnedited"), None);
        ok(&mut s, "edit.undo", json!({}));
        assert_eq!(field(&s, id, "titleUnedited"), Some(json!(true)));
        assert_eq!(
            ok(&mut s, "topic.get", json!({"topic":id}))["title"],
            "标注"
        );
    }
}

#[test]
fn callout_rejects_an_invalid_selection_without_partial_changes() {
    let mut s = from_content(
        r#"[
        {"id":"s","rootTopic":{"id":"r","children":{"attached":[
            {"id":"a","children":{"callout":[{"id":"old","title":"旧标注"}]}},
            {"id":"locked","boundaries":[{"range":"(0,0)"}],"children":{"attached":[{"id":"child"}]}},
            {"id":"grid","structureClass":"org.xmind.ui.grid"},
            {"id":"table","structureClass":"org.xmind.ui.treetable.toptitle","children":{"attached":[{"id":"cell"}]}}
        ]}}},
        {"id":"s2","rootTopic":{"id":"other"}}
    ]"#,
    );
    let before = s.doc().clone();
    for selection in [
        json!([]),
        json!(["r", 1]),
        json!(["r", "r"]),
        json!(["r", "missing"]),
        json!(["r", "other"]),
        json!(["r", "a"]),
        json!(["r", "old"]),
        json!(["r", "locked"]),
        json!(["r", "grid"]),
        json!(["r", "cell"]),
    ] {
        let err = run(&mut s, "topic.addCallout", json!({"topic":selection})).unwrap_err();
        assert!(
            matches!(err.code(), "refused" | "bad-args"),
            "{selection}: {err}"
        );
        assert!(s.doc().content_eq(&before));
        assert_eq!(s.doc().revision(), before.revision());
        assert!(!s.is_dirty() && !s.can_undo());
    }
    ok(&mut s, "topic.addCallout", json!({"topic":"r"}));
}

#[test]
fn session_add_floating() {
    let mut s = launch_plan();
    let v = ok(
        &mut s,
        "topic.addFloating",
        json!({"sheet":1,"title":"甲","x":-44.5,"y":195.75}),
    );
    let id = v["id"].as_str().unwrap().to_owned();
    let pos = field(&s, &id, "position");
    assert_eq!(pos, Some(json!({"x":-44.5,"y":195.75})));
    let sel = ok(&mut s, "select.floating", json!({"sheet":1}));
    assert_eq!(sel["topics"], json!([id]));

    let v2 = ok(
        &mut s,
        "topic.addFloating",
        json!({"sheet":1,"title":"乙","x":10.0,"y":20.0}),
    );
    let id2 = v2["id"].as_str().unwrap().to_owned();

    ok(&mut s, "edit.undo", json!({}));
    let sel = ok(&mut s, "select.floating", json!({"sheet":1}));
    assert_eq!(sel["topics"], json!([id]));

    ok(&mut s, "edit.redo", json!({}));
    let sel = ok(&mut s, "select.floating", json!({"sheet":1}));
    assert_eq!(sel["topics"], json!([id, id2]));

    let sel0 = ok(&mut s, "select.floating", json!({"sheet":0}));
    assert!(sel0["topics"].as_array().unwrap().is_empty());

    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    let sel = ok(&mut s, "select.floating", json!({"sheet":1}));
    assert_eq!(sel["topics"], json!([]));

    let dir = TempDir::new("floating");
    let path = dir.path("two.xmind");
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let mut reopened = Session::open(path.as_ref()).unwrap();
    let sel = ok(&mut reopened, "select.floating", json!({"sheet":1}));
    assert_eq!(sel["topics"], json!([id, id2]));
    assert_eq!(
        field(&reopened, &id, "position"),
        Some(json!({"x":-44.5,"y":195.75}))
    );
    assert_eq!(
        field(&reopened, &id2, "position"),
        Some(json!({"x":10.0,"y":20.0}))
    );
}

#[test]
fn floating_rejects_invalid_coordinates_and_page_before_editing() {
    let mut s = Session::blank();
    let rev = s.doc().revision();
    for args in [
        json!({"x":0}),
        json!({"x":"x","y":"x"}),
        json!({"x":null,"y":0}),
        json!({"x":1,"y":-2e7}),
        json!({"sheet":99,"x":0,"y":1}),
    ] {
        assert!(run(&mut s, "topic.addFloating", args).is_err());
    }
    assert_eq!(s.doc().revision(), rev);
    assert!(!s.is_dirty());
}

#[test]
fn floating_branch_stays_visible_beside_folded_root_and_preserves_unknown_data() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","branch":"folded","children":{"attached":[{"id":"a","title":"隐藏"}],"detached":[{"id":"f","title":"原有","position":{"x":-80,"y":155},"unknown":[42]},{"id":"bad","position":{"x":"未知","y":2}}]}}"#,
    );
    let before = s.doc().clone();
    let result = ok(&mut s, "topic.addFloating", json!({"x":250,"y":90}));
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    assert_eq!(layout.nodes.len(), 3);
    assert_eq!(layout.nodes[0].hidden, 2);
    assert_eq!(layout.nodes[1].topic, s.doc().find("f").unwrap());
    assert_eq!(
        layout.nodes[2].topic,
        s.doc().find(result["id"].as_str().unwrap()).unwrap()
    );
    assert_eq!(field(&s, "f", "unknown"), Some(json!([42])));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
}
#[test]
fn floating_protects_unparsed_children() {
    let mut s = from_root(r#"{"id":"r","title":"根","children":{"detached":{"unknown":true}}}"#);
    let before = s.doc().clone();
    assert!(run(&mut s, "topic.addFloating", json!({"x":2,"y":3})).is_err());
    assert!(s.doc().content_eq(&before));
}

#[test]
fn move_left_locked_parent_refused() {
    let raw = r#"{
            "id": "r",
            "class": "topic",
            "title": "根",
            "structureClass": "org.xmind.ui.org-chart.down",
            "boundaries": [{"id": "b", "range": "(0,0)"}],
            "children": {
                "attached": [
                    {"id": "x", "title": "X"},
                    {"id": "y", "title": "Y"}
                ]
            }
        }"#;
    let mut s = from_root(raw);
    let before = tree(&mut s, 0);
    assert_eq!(
        run(&mut s, "topic.moveLeft", json!({"topic":"y"}))
            .unwrap_err()
            .code(),
        "refused"
    );
    assert_eq!(tree(&mut s, 0), before);
}
#[test]
fn move_left_rejects_non_horizontal_and_root() {
    let mut s = Session::blank_seeded(11);
    let r = root(&mut s, 0);
    add(&mut s, &r, "a");
    let b = add(&mut s, &r, "b");
    let before = tree(&mut s, 0);
    for key in [r, b] {
        assert_eq!(
            run(&mut s, "topic.moveLeft", json!({"topic":key}))
                .unwrap_err()
                .code(),
            "bad-args"
        );
    }
    assert_eq!(tree(&mut s, 0), before);
}

#[test]
fn move_left_order() {
    for (structure, which) in [
        ("org-chart.down", 1usize),
        ("timeline.horizontal.rtl", 0usize),
    ] {
        let mut s = Session::blank_seeded(11);
        let r = root(&mut s, 0);
        let ids = [
            add(&mut s, &r, "a"),
            add(&mut s, &r, "b"),
            add(&mut s, &r, "c"),
        ];
        add(&mut s, &ids[1], "d");
        ok(
            &mut s,
            "structure.set",
            json!({"topic": r, "structure": structure}),
        );
        let before = tree(&mut s, 0);
        let v = ok(&mut s, "topic.moveLeft", json!({"topic": ids[which]}));
        assert_eq!(v["moved"], true);
        assert_eq!(tree(&mut s, 0), "中心主题\n  b\n    d\n  a\n  c");
        let other = if which == 1 { &ids[1] } else { &ids[2] };
        let v2 = ok(&mut s, "topic.moveLeft", json!({"topic": other}));
        assert_eq!(v2["moved"], false);
        ok(&mut s, "edit.undo", json!({}));
        assert_eq!(tree(&mut s, 0), before);
        ok(&mut s, "edit.redo", json!({}));
        assert_eq!(tree(&mut s, 0), "中心主题\n  b\n    d\n  a\n  c");
    }
}

#[test]
fn move_right_order() {
    for (structure, which) in [
        ("org-chart.up", 0usize),
        ("timeline.horizontal", 0),
        ("timeline.horizontal.rtl", 1),
        ("timeline.sided.horizontal.rtl", 1),
        ("fishbone.rightHeaded", 1),
    ] {
        let mut s = Session::blank_seeded(11);
        let r = root(&mut s, 0);
        let ids = [
            add(&mut s, &r, "a"),
            add(&mut s, &r, "b"),
            add(&mut s, &r, "c"),
        ];
        ok(
            &mut s,
            "structure.set",
            json!({"topic": r, "structure": structure}),
        );
        let before = tree(&mut s, 0);
        let v = ok(&mut s, "topic.moveRight", json!({"topic": ids[which]}));

        assert_eq!(v["index"], 1 - which);
        assert_eq!(tree(&mut s, 0), "中心主题\n  b\n  a\n  c");
        let last = if which == 0 { 2 } else { 1 };
        let mv = ok(&mut s, "topic.moveRight", json!({"topic": ids[last]}));
        assert_eq!(mv["moved"], false);
        ok(&mut s, "edit.undo", json!({}));
        assert_eq!(tree(&mut s, 0), before);
    }
}

#[test]
fn move_right_protected() {
    let mut s = from_root(
        r#"{
        "id":"r","class":"topic","title":"根",
        "structureClass":"org.xmind.ui.org-chart.down",
        "boundaries":[{"id":"b","range":"(0,0)"}],
        "children":{"attached":[
            {"id":"x","title":"X"},
            {"id":"y","title":"Y"}
        ]}
    }"#,
    );
    let before = tree(&mut s, 0);
    let err = run(&mut s, "topic.moveRight", json!({"topic":"x"})).unwrap_err();
    assert_eq!(err.code(), "refused");
    assert_eq!(tree(&mut s, 0), before);
}

#[test]
fn move_right_follows_the_local_parent_and_rejects_hidden_children() {
    let mut s = Session::blank_seeded(11);
    let r = root(&mut s, 0);
    let p = add(&mut s, &r, "p");
    let a = add(&mut s, &p, "a");
    add(&mut s, &p, "b");
    ok(
        &mut s,
        "structure.set",
        json!({"topic":r,"structure":"org-chart.down"}),
    );
    ok(&mut s, "topic.moveRight", json!({"topic":a}));
    assert_eq!(tree(&mut s, 0), "中心主题\n  p\n    b\n    a");
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "topic.setFolded", json!({"topic":p,"folded":true}));
    assert_eq!(
        run(&mut s, "topic.moveRight", json!({"topic":a}))
            .unwrap_err()
            .code(),
        "bad-args"
    );
    ok(&mut s, "edit.undo", json!({}));
    ok(
        &mut s,
        "structure.set",
        json!({"topic":p,"structure":"logic.right"}),
    );
    assert_eq!(
        run(&mut s, "topic.moveRight", json!({"topic":a}))
            .unwrap_err()
            .code(),
        "bad-args"
    );
    assert_eq!(tree(&mut s, 0), "中心主题\n  p\n    a\n    b");
}
