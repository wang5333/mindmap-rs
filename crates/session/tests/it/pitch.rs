use super::*;

#[test]
fn test_pitch_present() {
    let mut s = launch_plan();
    assert!(run(&mut s, "pitch.present", json!({"sheet":99})).is_err());

    // 第一张画布普通树：先序 发布会/内容/讲稿/第二版/演示/场地/投影/确认
    let v = ok(&mut s, "pitch.present", json!({"sheet": 0}));
    assert_eq!(v["index"], 0);
    assert_eq!(v["total"], 8);
    assert_eq!(v["fullScreen"], true);
    assert_eq!(v["sheetIndex"], 0);

    let pitch = s.view().pitch.as_ref().unwrap();
    let expected_titles = [
        "发布会",
        "内容",
        "讲稿",
        "第二版",
        "演示",
        "场地",
        "投影",
        "确认",
    ];
    let expected_parents = [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(1),
        Some(0),
        Some(5),
        Some(0),
    ];

    let slides = &pitch.slides;
    assert_eq!(slides.len(), expected_titles.len());
    for (i, (slide, title)) in slides.iter().zip(expected_titles.iter()).enumerate() {
        assert_eq!(slide.title, *title, "第{}个标题不匹配", i);
        assert_eq!(slide.parent, expected_parents[i], "第{}个父页索引不匹配", i);
    }

    // 演说期间也不允许切换到另一画布重启
    let r = run(&mut s, "pitch.present", json!({"sheet": 1}));
    assert!(r.is_err());

    // 重复启动应拒绝
    let r2 = run(&mut s, "pitch.present", json!({"sheet": 0}));
    assert!(r2.is_err());

    // 退出演说
    let _v2 = ok(&mut s, "pitch.present", json!({"enabled": false}));
    assert!(s.view().pitch.is_none());
}

#[test]
fn pitch_and_zen_are_exclusive() {
    let mut s = Session::blank();

    // 初始状态：pitch.present 成功，total=1，index=0
    let v = ok(&mut s, "pitch.present", json!({}));
    assert_eq!(v["total"], json!(1));
    assert_eq!(v["index"], json!(0));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    // 演说期间 zen.toggle 应被拒绝
    let r = run(&mut s, "zen.toggle", json!({}));
    assert!(r.is_err());

    // 退出演说
    ok(&mut s, "pitch.present", json!({"enabled": false}));

    // 反过来：先 zen.toggle 再 pitch.present 也应拒绝
    let mut s2 = Session::blank();
    let r2 = run(&mut s2, "zen.toggle", json!({}));
    assert!(r2.is_ok());
    let r3 = run(&mut s2, "pitch.present", json!({}));
    assert!(r3.is_err());
}

#[test]
fn test_pitch_present_windowed() {
    let mut s = launch_plan();
    let v = ok(&mut s, "pitch.presentWindowed", json!({"sheet": 1}));
    assert_eq!(v["title"], "现场值班");
    assert_eq!(v["sheetIndex"], 1);
    assert_eq!(v["total"], 4);
    assert_eq!(v["fullScreen"], false);
    assert!(run(&mut s, "pitch.present", json!({})).is_err());
    assert!(!s.view().pitch.as_ref().unwrap().full_screen);
}

#[test]
fn test_pitch_session_navigation() {
    let mut s = launch_plan();

    // 未开始演说时执行 pitch.next 应报错
    assert!(run(&mut s, "pitch.next", json!({})).is_err());

    // 启动演说，返回 index=0, title, total
    let result = ok(&mut s, "pitch.present", json!({}));
    assert_eq!(result["index"], json!(0));
    assert!(result["title"].is_string());
    assert_eq!(result["total"], json!(8));

    // 先序顺序：0发布会 1内容 2讲稿 3第二版 4演示 5场地 6投影 7确认
    let expected_titles = [
        "发布会",
        "内容",
        "讲稿",
        "第二版",
        "演示",
        "场地",
        "投影",
        "确认",
    ];

    // 逐页前进并断言标题
    assert_eq!(result["title"], expected_titles[0]);
    for (i, title) in expected_titles.iter().enumerate().skip(1) {
        let r = ok(&mut s, "pitch.next", json!({}));
        assert_eq!(r["index"], json!(i));
        assert_eq!(r["title"], json!(title));
    }

    // 末页再按，index 停在 7 不动
    let r = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(r["index"], json!(7));
    assert_eq!(r["title"], json!("确认"));
}

#[test]
fn test_session_pitch() {
    let mut s = launch_plan();

    // 未开始演说时 pitch.next 应报错
    assert!(run(&mut s, "pitch.next", json!({})).is_err());
    assert!(run(&mut s, "pitch.prev", json!({})).is_err());

    // 启动演说
    let v = ok(&mut s, "pitch.present", json!({}));
    assert_eq!(v["index"], json!(0));
    assert_eq!(v["title"], json!("发布会"));
    assert_eq!(v["total"], json!(8));

    // 先序下标 0→1→2→3→4→5→6→7
    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(1));
    assert_eq!(v["title"], json!("内容"));

    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(2));
    assert_eq!(v["title"], json!("讲稿"));

    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(3));
    assert_eq!(v["title"], json!("第二版"));

    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(4));
    assert_eq!(v["title"], json!("演示"));

    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(5));
    assert_eq!(v["title"], json!("场地"));

    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(6));
    assert_eq!(v["title"], json!("投影"));

    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], json!(7));
    assert_eq!(v["title"], json!("确认"));

    // 回退两次：7→6→5
    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(6));
    assert_eq!(v["title"], json!("投影"));

    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(5));
    assert_eq!(v["title"], json!("场地"));

    // 首页再退，saturating_sub 停留
    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(4));

    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(3));

    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(2));

    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(1));

    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(0));
    assert_eq!(v["title"], json!("发布会"));

    // 首页再退仍停留
    let v = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v["index"], json!(0));
    assert_eq!(v["title"], json!("发布会"));
}

#[test]
fn pitch_single_page_boundary() {
    let mut s = Session::blank();
    let start_topic = ok(&mut s, "pitch.presentWindowed", json!({}))["topic"]
        .as_str()
        .unwrap()
        .to_string();
    let v1 = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v1["topic"].as_str().unwrap_or_default(), start_topic);
    assert_eq!(v1["index"].as_i64(), Some(0));
    assert_eq!(v1["total"].as_i64(), Some(1));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    let v2 = ok(&mut s, "pitch.prev", json!({}));
    assert_eq!(v2["topic"].as_str().unwrap_or_default(), start_topic);
    assert_eq!(v2["index"].as_i64(), Some(0));
    assert_eq!(v2["total"].as_i64(), Some(1));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn test_pitch_exit() {
    let mut s = Session::blank();
    ok(&mut s, "pitch.present", json!({}));
    let v = ok(&mut s, "pitch.exit", json!({}));
    assert_eq!(v["exited"], json!(true));
    let v2 = ok(&mut s, "pitch.exit", json!({}));
    assert_eq!(v2["exited"], json!(false));
    assert!(s.view().pitch.is_none());
    assert!(!s.can_undo());
    assert!(!s.is_dirty());
}

#[test]
fn pitch_show_shortcuts() {
    let mut s = Session::blank();
    let id = "pitch.showShortcuts";

    // 未演说时拒绝
    let r = run(&mut s, id, json!({}));
    assert!(r.is_err());

    // 启动演说
    run(&mut s, "pitch.present", json!({})).unwrap();

    // 空参切换：默认关 → 开
    let v = run(&mut s, id, json!({})).unwrap();
    assert_eq!(v["enabled"], true);

    // 显式开
    let v = run(&mut s, id, json!({"enabled": true})).unwrap();
    assert_eq!(v["enabled"], true);

    // 切换关
    let v = run(&mut s, id, json!({"enabled": false})).unwrap();
    assert_eq!(v["enabled"], false);

    ok(&mut s, id, json!({"enabled":true}));
    assert!(s.view().pitch.as_ref().unwrap().shortcuts);
    // 退出后重启，shortcuts 为假
    run(&mut s, "pitch.exit", json!({})).unwrap();
    run(&mut s, "pitch.present", json!({})).unwrap();
    assert!(!s.view().pitch.as_ref().unwrap().shortcuts);
}

#[test]
fn test_pitch_skip_branch() {
    let mut s = launch_plan();
    assert!(run(&mut s, "pitch.skipBranch", json!({})).is_err());
    ok(&mut s, "pitch.present", json!({}));
    let v = ok(&mut s, "pitch.skipBranch", json!({}));
    assert_eq!(v["index"], json!(0));
    let v = ok(&mut s, "pitch.next", json!({}));
    assert_eq!(v["index"], 1);
    let v = ok(&mut s, "pitch.skipBranch", json!({}));
    assert_eq!(v["index"], 5);
    let v = ok(&mut s, "pitch.skipBranch", json!({}));
    assert_eq!(v["index"], 7);
    let v = ok(&mut s, "pitch.skipBranch", json!({}));
    assert_eq!(v["index"], 7);
}

#[test]
fn test_skip_branch_cross_ancestor_boundary() {
    let mut s = launch_plan();
    ok(&mut s, "pitch.present", json!({}));

    // 前进三次到达深度 3 的第二版
    ok(&mut s, "pitch.next", json!({}));
    ok(&mut s, "pitch.next", json!({}));
    ok(&mut s, "pitch.next", json!({}));

    // 第一次 skipBranch：从深度 3 跳到深度 2 的"演示"（索引 4）
    let r1 = ok(&mut s, "pitch.skipBranch", json!({}));
    assert_eq!(r1["title"], json!("演示"));
    assert_eq!(r1["index"], json!(4));

    // 第二次 skipBranch：从深度 2 跳到深度 1 的"场地"（索引 5）
    let r2 = ok(&mut s, "pitch.skipBranch", json!({}));
    assert_eq!(r2["title"], json!("场地"));
    assert_eq!(r2["index"], json!(5));
}

#[test]
fn test_pitch_back_parent() {
    let mut s = launch_plan();
    // 未开演说时调用应返回错误
    assert!(run(&mut s, "pitch.backParent", json!({})).is_err());
    // 启动演说
    ok(&mut s, "pitch.present", json!({}));
    // 循环 next 四次到达演示页
    for _ in 0..4 {
        ok(&mut s, "pitch.next", json!({}));
    }
    // 调用 backParent 一次，应返回父页 index=1, title=内容
    let result = ok(&mut s, "pitch.backParent", json!({}));
    assert_eq!(result["index"], json!(1));
    assert_eq!(result["title"], json!("内容"));
    // 再调一次 backParent，index=1 的父页为 0（根）
    let result = ok(&mut s, "pitch.backParent", json!({}));
    assert_eq!(result["index"], json!(0));
    // 最后再调仍为 0（根停留）
    let result = ok(&mut s, "pitch.backParent", json!({}));
    assert_eq!(result["index"], json!(0));
}

#[test]
fn test_pitch_toggle_animation() {
    let mut s = Session::blank();
    assert!(run(&mut s, "pitch.toggleAnimation", json!({})).is_err());
    ok(&mut s, "pitch.present", json!({}));
    let r = ok(&mut s, "pitch.toggleAnimation", json!({}));
    assert_eq!(r["enabled"], json!(true));
    let r = ok(&mut s, "pitch.toggleAnimation", json!({"enabled": true}));
    assert_eq!(r["enabled"], json!(true));
    let r = ok(&mut s, "pitch.toggleAnimation", json!({}));
    assert_eq!(r["enabled"], json!(false));
}

#[test]
fn test_pitch_theme_and_aspect_ratio_and_delivery() {
    let mut s = Session::blank();
    assert_eq!(s.view().pitch_options.theme, "auto");
    assert_eq!(s.view().pitch_options.aspect_ratio, "16:9");
    assert_eq!(s.view().pitch_options.delivery, "allAtOnce");

    let r = ok(&mut s, "pitch.theme", json!({"theme": "dark"}));
    assert_eq!(r["theme"], json!("dark"));
    assert_eq!(s.view().pitch_options.theme, "dark");
    assert!(run(&mut s, "pitch.theme", json!({"theme": "neon"})).is_err());

    let r = ok(&mut s, "pitch.aspectRatio", json!({"ratio": "4:3"}));
    assert_eq!(r["ratio"], json!("4:3"));
    assert_eq!(s.view().pitch_options.aspect_ratio, "4:3");
    assert!(run(&mut s, "pitch.aspectRatio", json!({"ratio": "21:9"})).is_err());

    let r = ok(&mut s, "pitch.delivery", json!({"mode": "byBranch"}));
    assert_eq!(r["mode"], json!("byBranch"));
    assert_eq!(s.view().pitch_options.delivery, "byBranch");
    assert!(run(&mut s, "pitch.delivery", json!({"mode": "random"})).is_err());

    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn test_pitch_topic_slide_hides_branch_from_presentation() {
    let mut s = launch_plan();
    let root_id = root(&mut s, 0);
    // 中心主题不可隐藏
    assert!(
        run(
            &mut s,
            "pitch.topicSlide",
            json!({"topic": root_id, "enabled": false})
        )
        .is_err()
    );

    let content_key = s.doc().topic(s.doc().sheets()[0].root).unwrap().children()[0];
    let content_id = s.doc().topic(content_key).unwrap().id.clone();

    // 隐藏「内容」分支（含其 3 个后代），总页数从 8 变为 4
    let r = ok(
        &mut s,
        "pitch.topicSlide",
        json!({"topic": content_id, "enabled": false}),
    );
    assert_eq!(r["enabled"], json!(false));

    let p = ok(&mut s, "pitch.present", json!({}));
    assert_eq!(p["total"], json!(4));
    ok(&mut s, "pitch.exit", json!({}));

    // 省略 enabled 切换回显示
    let r = ok(&mut s, "pitch.topicSlide", json!({"topic": content_id}));
    assert_eq!(r["enabled"], json!(true));
    let p = ok(&mut s, "pitch.present", json!({}));
    assert_eq!(p["total"], json!(8));
}

#[test]
fn test_pitch_image_position_list_slide_and_layout() {
    let mut s = launch_plan();
    let child_key = s.doc().topic(s.doc().sheets()[0].root).unwrap().children()[0];
    let child_id = s.doc().topic(child_key).unwrap().id.clone();

    // 全局与单主题图片位置
    let r = ok(&mut s, "pitch.imagePosition", json!({"position": "right"}));
    assert_eq!(r["topic"], Value::Null);
    assert_eq!(r["position"], json!("right"));
    assert_eq!(s.view().pitch_options.default_image_position, "right");

    let r = ok(
        &mut s,
        "pitch.imagePosition",
        json!({"topic": child_id, "position": "background"}),
    );
    assert_eq!(r["topic"], json!(child_id));
    assert_eq!(
        s.view().pitch_options.image_positions.get(&child_id),
        Some(&"background")
    );
    assert!(run(&mut s, "pitch.imagePosition", json!({"position": "center"})).is_err());

    // 全局与单主题列表样式
    let r = ok(&mut s, "pitch.listSlide", json!({"style": "numbered"}));
    assert_eq!(r["style"], json!("numbered"));
    assert_eq!(s.view().pitch_options.default_list_slide, "numbered");
    let r = ok(
        &mut s,
        "pitch.listSlide",
        json!({"topic": child_id, "style": "card"}),
    );
    assert_eq!(r["style"], json!("card"));
    assert_eq!(
        s.view().pitch_options.list_slides.get(&child_id),
        Some(&"card")
    );
    assert!(run(&mut s, "pitch.listSlide", json!({"style": "invalid"})).is_err());

    // 全局与单主题页面布局
    let r = ok(&mut s, "pitch.layout", json!({"layout": "split"}));
    assert_eq!(r["layout"], json!("split"));
    assert_eq!(s.view().pitch_options.default_layout, "split");
    let r = ok(
        &mut s,
        "pitch.layout",
        json!({"topic": child_id, "layout": "gallery"}),
    );
    assert_eq!(r["layout"], json!("gallery"));
    assert_eq!(
        s.view().pitch_options.layouts.get(&child_id),
        Some(&"gallery")
    );
    assert!(run(&mut s, "pitch.layout", json!({"layout": "unknown"})).is_err());
}

#[test]
fn test_pitch_summary_slide_and_branding() {
    let mut s = launch_plan();
    // 默认关闭总结页
    assert!(!s.view().pitch_options.summary_slide);
    let r = ok(&mut s, "pitch.summarySlide", json!({}));
    assert_eq!(r["enabled"], json!(true));
    assert!(s.view().pitch_options.summary_slide);

    // 启动演说应多出 1 张总结页（8 + 1 = 9）
    let p = ok(&mut s, "pitch.present", json!({}));
    assert_eq!(p["total"], json!(9));
    assert_eq!(
        s.view()
            .pitch
            .as_ref()
            .unwrap()
            .slides
            .last()
            .unwrap()
            .title,
        "总结"
    );
    ok(&mut s, "pitch.exit", json!({}));

    let r = ok(&mut s, "pitch.summarySlide", json!({"enabled": false}));
    assert_eq!(r["enabled"], json!(false));

    // 品牌标识：默认 true，设置文字不改变开关；空字符串清空文字
    assert!(s.view().pitch_options.branding);
    let r = ok(&mut s, "pitch.branding", json!({"text": "Mindmap Lab"}));
    assert_eq!(r["enabled"], json!(true));
    assert_eq!(r["text"], json!("Mindmap Lab"));
    let r = ok(&mut s, "pitch.branding", json!({"enabled": false}));
    assert_eq!(r["enabled"], json!(false));
    let r = ok(&mut s, "pitch.branding", json!({"text": "   "}));
    assert_eq!(r["text"], Value::Null);
}

#[test]
fn test_outline_export_print() {
    let mut s = launch_plan();
    let dir = std::env::temp_dir().join(format!(
        "mm-outline-print-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let pdf_path = dir.join("outline.pdf");

    let r = ok(
        &mut s,
        "outline.exportPrint",
        json!({"path": pdf_path.to_str().unwrap()}),
    );
    assert_eq!(r["content"], json!("outline"));
    assert_eq!(r["pages"], json!(1));
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4\n"));

    // 未指定 overwrite 时拒绝覆盖
    assert!(
        run(
            &mut s,
            "outline.exportPrint",
            json!({"path": pdf_path.to_str().unwrap()})
        )
        .is_err()
    );
    // overwrite=true 允许覆盖
    let r2 = ok(
        &mut s,
        "outline.exportPrint",
        json!({"path": pdf_path.to_str().unwrap(), "overwrite": true}),
    );
    assert_eq!(r2["content"], json!("outline"));

    // 非 .pdf 后缀拒绝
    let bad_path = dir.join("outline.txt");
    assert!(
        run(
            &mut s,
            "outline.exportPrint",
            json!({"path": bad_path.to_str().unwrap()})
        )
        .is_err()
    );

    let _ = std::fs::remove_dir_all(&dir);
}
