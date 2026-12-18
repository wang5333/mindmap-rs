//! P1 攻坚 · W5 剪贴板/编辑/画布/导入/文件/设置 行为测试。
//! 每个测试先断言真实产物（包内字节、重映射引用、持久化文件），再断言撤销/重做与拒绝路径。
use super::*;

// ---------- #123 edit.paste 跨文档资源迁移与选区外引用 ----------

#[test]
fn p1_123_paste_migrates_resource_bytes_into_target_package() {
    let content = r#"[{"id":"s","rootTopic":{"id":"r","children":{"attached":[
        {"id":"a","href":"xap:resources/data.bin","title":"带资源"},
        {"id":"b","title":"普通"}
    ]}}}]"#;
    let mut s = Session::from_bytes(stored_zip(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/data.bin":{}}}"#,
        ),
        ("resources/data.bin", b"\x01\x02payload-bytes"),
    ]))
    .unwrap();
    ok(&mut s, "edit.copy", json!({"topic": "a"}));
    ok(&mut s, "file.newTab", json!({}));
    // 跨文档粘贴：含包内资源的主题必须成功，且字节真实复制进目标包
    let dest = root(&mut s, 0);
    let v = ok(&mut s, "edit.paste", json!({"topic": dest}));
    let new_id = v["ids"][0].as_str().unwrap().to_string();
    let href = field(&s, &new_id, "href").expect("粘贴后仍应有 href");
    let entry = href
        .as_str()
        .unwrap()
        .strip_prefix("xap:")
        .expect("引用必须仍是包内资源")
        .to_string();
    assert_eq!(
        s.package().entry_bytes(&entry).unwrap().as_deref(),
        Some(&b"\x01\x02payload-bytes"[..]),
        "资源字节必须真实进入目标包"
    );
    // 保存后重开，引用与字节依旧
    let dir = TempDir::new("p1-123-migrate");
    let path = dir.path("merged.xmind");
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let back = Session::open(std::path::Path::new(&path)).unwrap();
    let href2 = field(&back, &new_id, "href").unwrap();
    let entry2 = href2.as_str().unwrap().strip_prefix("xap:").unwrap();
    assert_eq!(
        back.package().entry_bytes(entry2).unwrap().as_deref(),
        Some(&b"\x01\x02payload-bytes"[..])
    );
    // 撤销后目标文档恢复原状，重做后资源仍在
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().find(&new_id).is_none());
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().find(&new_id).is_some());
}

#[test]
fn p1_123_paste_external_reference_policy_is_explicit() {
    // a 链接到选区外的 b：拷贝 a 后同文档粘贴成功（b 存在），跨文档粘贴明确拒绝
    let mut s = from_root(
        r##"{"id":"r","children":{"attached":[
        {"id":"a","title":"引用方","href":"xmind:#b"},
        {"id":"b","title":"被引用"}
    ]}}"##,
    );
    ok(&mut s, "edit.copy", json!({"topic": "a"}));
    // 同文档粘贴成功，引用原样保留
    let v = ok(&mut s, "edit.paste", json!({"topic": "r"}));
    let copied = v["ids"][0].as_str().unwrap();
    assert_eq!(field(&s, copied, "href"), Some(json!("xmind:#b")));
    ok(&mut s, "edit.undo", json!({}));
    // 跨文档粘贴明确报错且不产生半次修改
    ok(&mut s, "file.newTab", json!({}));
    let dest = root(&mut s, 0);
    let err = run(&mut s, "edit.paste", json!({"topic": dest})).unwrap_err();
    assert!(
        err.to_string().contains("选区外的引用"),
        "报错必须明确说明选区外引用策略，实际：{err}"
    );
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn p1_123_paste_missing_resource_is_explicit_error() {
    // 包内缺失资源的主题：拷贝快照记录缺失，粘贴时明确报错而不是静默丢引用
    let mut s = from_root(
        r#"{"id":"r","children":{"attached":[
        {"id":"a","href":"xap:resources/gone.bin","title":"缺资源"},
        {"id":"b","title":"乙"}
    ]}}"#,
    );
    ok(&mut s, "edit.copy", json!({"topic": "a"}));
    let err = run(&mut s, "edit.paste", json!({"topic": "b"})).unwrap_err();
    assert!(
        err.to_string().contains("缺少包内资源"),
        "缺失资源必须明确报错，实际：{err}"
    );
    assert!(!s.is_dirty() && !s.can_undo());
}

// ---------- #350/#351/#352 画布拷贝/粘贴/复制：关系线、层序、复杂范围 ----------

/// 构造含关系线、外框、专区与层序的画布 JSON（end1/end2 指向主题，zone items 指向自由主题）。
fn complex_sheet_json() -> &'static str {
    r##"[{"id":"s","title":"复杂","arrangeableLayerOrder":["r","z1","f"],
    "relationships":[{"id":"rel1","end1Id":"a","end2Id":"b","title":"关联"}],
    "zones":[{"id":"z1","class":"zone","title":"专区","position":{"x":1,"y":2},"size":{"width":320,"height":200},"items":["f"],"folded":false}],
    "rootTopic":{"id":"r","title":"根","children":{
        "attached":[
            {"id":"a","title":"甲","boundaries":[{"id":"bd1","range":"(0,0)"}],"children":{"attached":[{"id":"a1","title":"甲一"}]}},
            {"id":"b","title":"乙"}
        ],
        "detached":[{"id":"f","title":"自由","position":{"x":9,"y":9}}]
    }}}]"##
}

#[test]
fn p1_350_sheet_copy_accepts_relationships_zones_layers_and_boundaries() {
    let mut s = from_content(complex_sheet_json());
    // 复杂范围画布现在必须能拷贝（改前被拒绝）
    let v = ok(&mut s, "sheet.copy", json!({}));
    assert_eq!(v["count"], 5);
    assert!(s.has_copied_sheet());
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn p1_350_351_sheet_copy_paste_remaps_relationships_zones_layers_and_pins() {
    let mut s = from_content(complex_sheet_json());
    ok(&mut s, "sheet.copy", json!({}));
    let v = ok(&mut s, "sheet.paste", json!({}));
    assert_eq!(v["sheetIndex"], 1);

    let doc = s.doc();
    let copy_sheet = &doc.sheets()[1];
    // 收集新画布主题 id（标题 → id）
    let mut ids = std::collections::HashMap::new();
    for key in doc.walk(copy_sheet.root) {
        let t = doc.topic(key).unwrap();
        ids.insert(t.title_str().to_string(), t.id.clone());
    }
    // 关系线 end1/end2 重映射到新主题 id，关系线自身 id 换新
    let rels = copy_sheet
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .expect("副本必须保留关系线");
    assert_eq!(rels.len(), 1);
    let rel = &rels[0];
    assert_ne!(rel["id"], json!("rel1"), "关系线 id 必须换新");
    assert_eq!(rel["end1Id"], json!(ids["甲"]));
    assert_eq!(rel["end2Id"], json!(ids["乙"]));
    assert_eq!(rel["title"], json!("关联"));
    // 外框随复杂范围复制，范围与 id 换新
    let key_a = doc.find(&ids["甲"]).unwrap();
    let boundaries = doc.topic(key_a).unwrap().extra.get("boundaries").unwrap();
    assert_eq!(boundaries[0]["range"], json!("(0,0)"));
    assert_ne!(
        boundaries[0]["id"],
        json!("bd1"),
        "外框 id 必须换新避免重复"
    );
    // 专区 items 重映射到新自由主题，专区 id 换新
    let zones = copy_sheet
        .extra
        .get("zones")
        .and_then(Value::as_array)
        .expect("副本必须保留专区");
    let new_zone = &zones[0];
    assert_ne!(new_zone["id"], json!("z1"));
    assert_eq!(new_zone["items"], json!([ids["自由"]]));
    // 层序数组整体重映射：根、专区、自由主题全部指向新 id
    let order = copy_sheet
        .extra
        .get("arrangeableLayerOrder")
        .and_then(Value::as_array)
        .expect("副本必须保留层序");
    assert_eq!(
        order,
        &vec![json!(ids["根"]), new_zone["id"].clone(), json!(ids["自由"])]
    );
    // 关系端点与专区引用的主题在副本中重新获得 pinned 保护：删除被拒绝
    let err = run(&mut s, "topic.delete", json!({"topic": ids["乙"]})).unwrap_err();
    assert!(
        matches!(err, CommandError::Model(_) | CommandError::BadArgs(_)),
        "被关系线引用的新主题删除必须被拒绝，实际：{err}"
    );
    // 撤销整步恢复，重做复原
    let before = 2usize;
    assert_eq!(s.doc().sheets().len(), before);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().sheets().len(), before);
}

#[test]
fn p1_351_sheet_paste_migrates_resources_across_documents() {
    let content = r#"[{"id":"s","title":"资源画布","rootTopic":{"id":"r","image":{"src":"xap:resources/pic.bin"},"title":"根","children":{"attached":[{"id":"a","href":"xap:resources/att.bin","title":"附件主题"}]}}}]"#;
    let mut s = Session::from_bytes(stored_zip(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/pic.bin":{},"resources/att.bin":{}}}"#,
        ),
        ("resources/pic.bin", b"PIC"),
        ("resources/att.bin", b"ATT"),
    ]))
    .unwrap();
    ok(&mut s, "sheet.copy", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    // 跨文档粘贴画布：资源字节必须真实迁移
    let v = ok(&mut s, "sheet.paste", json!({}));
    let new_root = v["rootTopic"].as_str().unwrap().to_string();
    let src = field(&s, &new_root, "image").unwrap()["src"]
        .as_str()
        .unwrap()
        .to_string();
    let pic_entry = src.strip_prefix("xap:").unwrap().to_string();
    assert_eq!(
        s.package().entry_bytes(&pic_entry).unwrap().as_deref(),
        Some(&b"PIC"[..]),
        "图片字节必须迁移进目标包"
    );
    let doc = s.doc();
    let sheet = &doc.sheets()[1];
    let child_key = doc.topic(sheet.root).unwrap().children()[0];
    let child = doc.topic(child_key).unwrap();
    let att_entry = child
        .extra
        .get("href")
        .and_then(Value::as_str)
        .and_then(|h| h.strip_prefix("xap:"))
        .expect("附件引用必须仍是包内资源")
        .to_string();
    assert_eq!(
        s.package().entry_bytes(&att_entry).unwrap().as_deref(),
        Some(&b"ATT"[..])
    );
    // 落盘重开后字节依旧可验证
    let dir = TempDir::new("p1-351");
    let path = dir.path("out.xmind");
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let back = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(
        back.package().entry_bytes(&pic_entry).unwrap().as_deref(),
        Some(&b"PIC"[..])
    );
}

#[test]
fn p1_352_sheet_duplicate_handles_protected_references_and_complex_ranges() {
    let mut s = from_content(complex_sheet_json());
    let before = s.doc().clone();
    // 含关系线（受保护引用）、外框（复杂范围）的画布现在必须能一步复制
    let v = ok(&mut s, "sheet.duplicate", json!({}));
    assert_eq!(v["sheetIndex"], 1);
    assert_ne!(s.doc().sheets()[1].id, "s");
    let doc = s.doc();
    let copy_sheet = &doc.sheets()[1];
    // 关系线重映射
    let rels = copy_sheet
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .expect("副本必须保留关系线");
    let mut ids = std::collections::HashMap::new();
    for key in doc.walk(copy_sheet.root) {
        let t = doc.topic(key).unwrap();
        ids.insert(t.title_str().to_string(), t.id.clone());
    }
    assert_eq!(rels[0]["end1Id"], json!(ids["甲"]));
    assert_eq!(rels[0]["end2Id"], json!(ids["乙"]));
    assert_ne!(rels[0]["id"], json!("rel1"));
    // 副本中的端点主题获得 pinned 保护
    let key_b = doc.find(&ids["乙"]).unwrap();
    assert!(
        doc.topic(key_b).unwrap().pinned,
        "副本画布中被关系线引用的主题必须重新 pinned"
    );
    // 原画布主题不受复制影响且 undo 一步还原
    assert_ne!(ids["乙"], "b");
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().sheets().len(), 2);
    // 副本里的副本再复制：新 id 全部唯一
    let v2 = ok(&mut s, "sheet.duplicate", json!({"sheet": 1}));
    assert_ne!(v2["id"], v["id"]);
    assert_eq!(s.doc().sheets().len(), 3);
}

// ---------- #174 topic.dragMove 普通主题拖出变自由主题 ----------

#[test]
fn p1_174_drag_move_converts_attached_topic_to_floating() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
        {"id":"a","title":"甲","children":{"attached":[{"id":"a1","title":"甲一"}]}},
        {"id":"b","title":"乙"}
    ]}}"#,
    );
    // 整棵子树随拖出转换为画布直属自由主题，坐标真实落位
    let v = ok(
        &mut s,
        "topic.move",
        json!({"topic": "a", "floating": true, "x": 120.0, "y": -80.0}),
    );
    assert_eq!(v["floating"], true);
    let doc = s.doc();
    let root_key = doc.find("r").unwrap();
    let a_key = doc.find("a").unwrap();
    let a = doc.topic(a_key).unwrap();
    assert!(matches!(a.slot(), mm_model::Slot::Aux(kind) if kind == "detached"));
    assert_eq!(a.parent(), Some(root_key));
    assert_eq!(a.extra["position"], json!({"x": 120.0, "y": -80.0}));
    // 子树完整随迁
    let a1_key = doc.find("a1").unwrap();
    assert_eq!(doc.topic(a1_key).unwrap().parent(), Some(a_key));
    // 原兄弟顺位的乙仍在 attached
    let root = doc.topic(root_key).unwrap();
    assert_eq!(root.children().len(), 1);
    // 撤销一步恢复原父子结构且 position 字段消失
    ok(&mut s, "edit.undo", json!({}));
    let doc = s.doc();
    let a = doc.topic(doc.find("a").unwrap()).unwrap();
    assert_eq!(a.slot(), &mm_model::Slot::Attached);
    assert!(a.extra.get("position").is_none());
    // 重做复原自由状态
    ok(&mut s, "edit.redo", json!({}));
    let a = s.doc().topic(s.doc().find("a").unwrap()).unwrap();
    assert!(matches!(a.slot(), mm_model::Slot::Aux(kind) if kind == "detached"));
}

#[test]
fn p1_174_drag_move_to_floating_rejects_invalid_cases() {
    let mut s = from_root(
        r#"{"id":"r","children":{"attached":[
        {"id":"pinned","title":"被引用"},
        {"id":"ref","href":"xmind:#pinned"},
        {"id":"locked","boundaries":[{"id":"bd","range":"(0,0)"}],"children":{"attached":[{"id":"lk"}]}}
    ]}}"#,
    );
    // 被引用保护的主题不能拖出（Detach 拒绝 pinned）
    assert!(
        run(
            &mut s,
            "topic.move",
            json!({"topic":"pinned","floating":true,"x":1.0,"y":1.0})
        )
        .is_err()
    );
    // 外框锁住的父主题下子主题不能拖出（范围错位）
    assert!(
        run(
            &mut s,
            "topic.move",
            json!({"topic":"lk","floating":true,"x":1.0,"y":1.0})
        )
        .is_err()
    );
    // 中心主题不能拖出
    assert!(
        run(
            &mut s,
            "topic.move",
            json!({"topic":"r","floating":true,"x":1.0,"y":1.0})
        )
        .is_err()
    );
    // 缺坐标或与 parent/dx/dy 混用都是参数错误
    assert!(
        run(
            &mut s,
            "topic.move",
            json!({"topic":"ref","floating":true,"x":1.0})
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "topic.move",
            json!({"topic":"ref","floating":true,"x":1.0,"y":1.0,"dx":1.0})
        )
        .is_err()
    );
    assert!(!s.is_dirty() && !s.can_undo());
}

// ---------- #354 sheet.move 引擎验证（桌面标签拖动接线另注） ----------

#[test]
fn p1_354_sheet_move_reorders_and_undo() {
    let mut s = Session::blank();
    ok(&mut s, "sheet.add", json!({"title": "二"}));
    ok(&mut s, "sheet.add", json!({"title": "三"}));
    // 末尾画布拖到最前（与标签拖动落点 index=0 一致）
    let v = ok(&mut s, "sheet.move", json!({"sheet": 2, "index": 0}));
    assert_eq!(v["moved"], true);
    let titles: Vec<&str> = s
        .doc()
        .sheets()
        .iter()
        .map(|sh| sh.title.as_deref().unwrap_or(""))
        .collect();
    assert_eq!(titles, ["三", "画布 1", "二"]);
    ok(&mut s, "edit.undo", json!({}));
    let titles: Vec<&str> = s
        .doc()
        .sheets()
        .iter()
        .map(|sh| sh.title.as_deref().unwrap_or(""))
        .collect();
    assert_eq!(titles, ["画布 1", "二", "三"]);
}

// ---------- #48 import.dragFolder 引擎验证 ----------

#[test]
fn p1_48_drag_folder_builds_real_folder_link() {
    let dir = TempDir::new("p1-48-folder");
    std::fs::write(dir.path("inside.txt"), b"x").unwrap();
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let v = ok(
        &mut s,
        "import.dragFolder",
        json!({"parent": r, "path": dir.path("")}),
    );
    let child_id = v["id"].as_str().unwrap().to_string();
    let href = field(&s, &child_id, "href").expect("文件夹链接");
    assert!(
        href.as_str().unwrap().starts_with("file://"),
        "链接应为 file:// URI，实际 {href}"
    );
    let title = s
        .doc()
        .topic(s.doc().find(&child_id).unwrap())
        .unwrap()
        .title_str()
        .to_string();
    assert!(!title.is_empty());
    // 不存在路径明确拒绝且不产生半次修改
    let probe = run(
        &mut s,
        "import.dragFolder",
        json!({"parent": r, "path": "/nonexistent/zzz"}),
    );
    assert!(probe.is_err(), "非存在路径应拒绝，实际结果：{probe:?}");
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().find(&child_id).is_none());
}

// ---------- #22 file.openRecent 跨重启保留真实缺口 ----------

#[test]
fn p1_22_recent_persists_across_restart_without_cloud_config() {
    // 未配置云存储时，打开文件写入的最近记录也必须跨「重启」（全新会话）保留：
    // 持久化落在偏好目录下 cloud-store/recent.json，而不是会话级临时目录。
    let dir = TempDir::new("p1-22-recent");
    let prefs_path = dir.path("settings/preferences.json");
    let doc_path = dir.path("doc.xmind");

    // 第一段会话（绑定偏好目录）：创建并保存文件，再经 file.open 命令打开它
    let mut first = Session::blank();
    first
        .load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    ok(&mut first, "file.saveAs", json!({"path": doc_path}));
    ok(&mut first, "file.open", json!({"path": doc_path}));
    drop(first); // 会话结束（模拟退出重启）

    // recent.json 必须真实存在于偏好目录的持久化存储中
    let recent_file = std::path::Path::new(&prefs_path)
        .parent()
        .unwrap()
        .join("cloud-store")
        .join("recent.json");
    assert!(
        recent_file.exists(),
        "recent.json 必须持久化到偏好目录，而不是会话级临时目录"
    );
    let on_disk: Vec<String> =
        serde_json::from_slice(&std::fs::read(&recent_file).unwrap()).unwrap();
    assert!(
        on_disk.iter().any(|p| p.ends_with("doc.xmind")),
        "磁盘 recent.json 必须包含打开过的文件，实际：{on_disk:?}"
    );

    // 第二段全新会话（模拟重启）绑定同一偏好目录：不传 storeDir 也能查到记录
    let mut second = Session::blank();
    second
        .load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let rec = ok(&mut second, "file.openRecent", json!({}));
    let paths: Vec<&str> = rec["paths"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        paths.iter().any(|p| p.ends_with("doc.xmind")),
        "跨重启后最近列表必须保留打开过的文件，实际：{paths:?}"
    );
    // 删除文件后如实汇报失效，pruneMissing 清理后跨会话保持
    std::fs::remove_file(&doc_path).unwrap();
    let rec2 = ok(&mut second, "file.openRecent", json!({}));
    assert_eq!(rec2["missingCount"], 1);
    let pruned = ok(
        &mut second,
        "file.openRecent",
        json!({"pruneMissing": true}),
    );
    assert_eq!(pruned["prunedCount"], 1);
    let mut third = Session::blank();
    third
        .load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let rec3 = ok(&mut third, "file.openRecent", json!({}));
    assert!(
        rec3["paths"].as_array().unwrap().is_empty(),
        "清理后跨会话必须保持空"
    );
}

// ---------- #36 file.properties 真实版本数核对 ----------

#[test]
fn p1_36_properties_reports_real_versions_and_encryption() {
    let dir = TempDir::new("p1-36-props");
    let store_dir = dir.path("store");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "甲");
    // 无版本时 versionCount 为 0
    let p0 = ok(&mut s, "file.properties", json!({}));
    assert_eq!(p0["versionCount"], 0);
    assert_eq!(p0["encrypted"], false);
    // 创建两个持久化版本后为 2，删除无关统计不干扰
    ok(
        &mut s,
        "file.versionHistory",
        json!({"action":"create","label":"v一","storeDir":store_dir}),
    );
    ok(
        &mut s,
        "file.versionHistory",
        json!({"action":"create","label":"v二","storeDir":store_dir}),
    );
    let p2 = ok(&mut s, "file.properties", json!({}));
    assert_eq!(p2["versionCount"], 2, "真实版本数");
    // 加密文档如实汇报 encrypted
    let enc_dir = TempDir::new("p1-36-enc");
    let enc_path = enc_dir.path("enc.xmind");
    let mut enc_src = Session::blank();
    ok(
        &mut enc_src,
        "file.setPassword",
        json!({ "password": "p1test密码" }),
    );
    ok(&mut enc_src, "file.saveAs", json!({"path": enc_path}));
    let mut enc =
        Session::open_with_password(std::path::Path::new(&enc_path), "p1test密码").unwrap();
    let pe = ok(&mut enc, "file.properties", json!({}));
    assert_eq!(pe["encrypted"], true, "加密文档必须如实汇报");
}

// ---------- #37 file.openAttachment 系统打开管线与失败反馈 ----------

#[test]
fn p1_37_open_attachment_launches_system_opener_and_reports() {
    let dir = TempDir::new("p1-37-open");
    let content = r#"[{"id":"s","rootTopic":{"id":"r","children":{"attached":[
        {"id":"a","title":"带附件","href":"xap:resources/note.txt"}
    ]}}}]"#;
    let mut s = Session::from_bytes(stored_zip(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/note.txt":{}}}"#,
        ),
        ("resources/note.txt", b"attachment-bytes"),
    ]))
    .unwrap();
    let out = dir.path("note.txt");
    // saveAndOpen：提取-保存-真实发起系统打开并反馈回执
    let v = ok(
        &mut s,
        "file.openAttachment",
        json!({"topic": "a", "path": out, "mode": "saveAndOpen", "confirmed": true, "opener": "/usr/bin/true"}),
    );
    assert_eq!(v["openRequested"], true);
    assert_eq!(v["openAttempted"], true, "必须真实发起系统打开");
    assert_eq!(v["openSpawned"], true);
    assert_eq!(std::fs::read(&out).unwrap(), b"attachment-bytes");
    // opener 明确不存在时反馈失败而不是假装成功
    let v2 = ok(
        &mut s,
        "file.openAttachment",
        json!({
            "topic": "a",
            "path": dir.path("note2.txt"),
            "mode": "saveAndOpen",
            "overwrite": true,
            "confirmed": true,
            "opener": "/nonexistent/definitely-not-a-real-opener"
        }),
    );
    assert_eq!(v2["openAttempted"], true);
    assert_eq!(v2["openSpawned"], false, "启动失败必须如实反馈");
    assert!(v2["openError"].as_str().is_some());
    // saveOnly 不发起打开
    let v3 = ok(
        &mut s,
        "file.openAttachment",
        json!({"topic": "a", "path": dir.path("note3.txt"), "mode": "saveOnly"}),
    );
    assert_eq!(v3["openRequested"], false);
    assert_eq!(v3["openAttempted"], false);
}

// ---------- #532 pref.shortcuts 搜索/录入/冲突/重设持久化 ----------

#[test]
fn p1_532_shortcuts_persist_across_restart_and_validate_input() {
    let dir = TempDir::new("p1-532-keys");
    let prefs_path = dir.path("cfg/preferences.json");

    let mut first = Session::blank();
    first
        .load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    // 录入：edit.undo 改自定义键位，制造与 redo 的冲突
    let set1 = ok(
        &mut first,
        "pref.shortcuts",
        json!({"action": "set", "command": "edit.undo", "shortcut": "Cmd+Shift+Z"}),
    );
    let conflicts: Vec<&str> = set1["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        conflicts.contains(&"edit.redo"),
        "⇧⌘Z 与 redo 默认键冲突必须提示，实际：{conflicts:?}"
    );
    // 未登记的命令 ID 录入必须拒绝（防录入错误键位到不存在的命令）
    assert!(
        run(
            &mut first,
            "pref.shortcuts",
            json!({"action": "set", "command": "no.such.command", "shortcut": "Cmd+Q"})
        )
        .is_err()
    );
    // 非法键位文本必须拒绝（无法被按键分派解析的录入没有意义）
    assert!(
        run(
            &mut first,
            "pref.shortcuts",
            json!({"action": "set", "command": "edit.undo", "shortcut": "NotAValidKey"})
        )
        .is_err()
    );
    // 搜索能按命令/标题/键位命中
    let hit = ok(
        &mut first,
        "pref.shortcuts",
        json!({"action": "search", "query": "undo"}),
    );
    assert!(
        hit["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["command"] == "edit.undo" && i["shortcut"] == "Cmd+Shift+Z")
    );
    drop(first);

    // 跨重启：全新会话绑定同一偏好文件，自定义键位仍在
    let mut second = Session::blank();
    second
        .load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let list = ok(&mut second, "pref.shortcuts", json!({"action": "list"}));
    let undo_entry = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["command"] == "edit.undo")
        .expect("重启后 undo 键位必须保留");
    assert_eq!(undo_entry["shortcut"], "Cmd+Shift+Z");
    assert_eq!(undo_entry["customized"], true);
    // 全部重设后持久化清空
    ok(&mut second, "pref.shortcuts", json!({"action": "resetAll"}));
    drop(second);
    let mut third = Session::blank();
    third
        .load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let list2 = ok(&mut third, "pref.shortcuts", json!({"action": "list"}));
    let undo_entry2 = list2["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["command"] == "edit.undo")
        .expect("重设后默认键位仍在");
    assert_eq!(undo_entry2["customized"], false);
}

// ---------- #137 edit.keepTextOnly 复杂对象安全清除 ----------

#[test]
fn p1_137_keep_text_only_clears_attachments_and_formulas_safely() {
    // 附件与公式不再被拒绝：按安全规则清除（解除引用/成对移除扩展），
    // 包内资源字节保留不删，未知字段仍然保留，整步事务可撤销。
    let content = r#"[{"id":"s","rootTopic":{"id":"r","title":"根","children":{"attached":[
        {"id":"a","title":"附件主题","href":"xap:resources/file.pdf",
         "extensions":[{"provider":"org.xmind.ui.attachment-meta","content":{"name":"file.pdf"}}]},
        {"id":"f","title":"公式主题",
         "image":{"src":"xap:resources/math.png","type":"image"},
         "extensions":[{"provider":"org.xmind.ui.mathJax","content":{"equation":"x^2"}}]},
        {"id":"u","title":"未知","customField":{"keep":1},"labels":["走"]}
    ]}}}]"#;
    let mut s = Session::from_bytes(stored_zip(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/file.pdf":{},"resources/math.png":{}}}"#,
        ),
        ("resources/file.pdf", b"pdf-bytes"),
        ("resources/math.png", b"png-bytes"),
    ]))
    .unwrap();

    let v = ok(
        &mut s,
        "edit.keepTextOnly",
        json!({"topic": ["a", "f", "u"]}),
    );
    assert_eq!(v["changed"], 3);
    // 附件引用解除（连 attachment-meta 扩展一起），资源字节仍在包内（只丢引用不丢字节）
    assert_eq!(field(&s, "a", "href"), None);
    assert_eq!(field(&s, "a", "extensions"), None);
    assert_eq!(
        s.package()
            .entry_bytes("resources/file.pdf")
            .ok()
            .flatten()
            .as_deref(),
        Some(b"pdf-bytes".as_slice())
    );
    // 公式渲染图与 mathJax 扩展成对移除，不留悬挂半对
    assert_eq!(field(&s, "f", "image"), None);
    assert_eq!(field(&s, "f", "extensions"), None);
    // 未知字段保留，标签清除
    assert_eq!(field(&s, "u", "customField"), Some(json!({"keep":1})));
    assert_eq!(field(&s, "u", "labels"), None);
    // 一步撤销全部恢复
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, "a", "href"),
        Some(json!("xap:resources/file.pdf"))
    );
    assert!(field(&s, "f", "image").is_some());
    assert!(field(&s, "f", "extensions").is_some());
}

#[test]
fn p1_137_keep_text_only_still_refuses_unknown_shapes_atomically() {
    // 未知形状的字段仍然明确拒绝且不丢字段、不产生半次修改（多选全原子）
    let content = r#"[{"id":"s","rootTopic":{"id":"r","children":{"attached":[
        {"id":"ok","title":"可清","labels":["x"]},
        {"id":"bad","title":"坏","image":{"src":"xap:resources/a.svg","future":2}}
    ]}}}]"#;
    let mut s = Session::from_bytes(stored_zip(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/a.svg":{}}}"#,
        ),
    ]))
    .unwrap();
    let before = s.doc().clone();
    let err = run(&mut s, "edit.keepTextOnly", json!({"topic": ["ok", "bad"]}));
    assert!(err.is_err());
    let msg = format!("{:?}", err.unwrap_err());
    assert!(
        msg.contains("image") || msg.contains("未知"),
        "错误必须说明拒绝原因：{msg}"
    );
    assert!(s.doc().content_eq(&before), "多选任一拒绝时全原子回滚");
    assert!(!s.is_dirty());
}

// ---------- #143 edit.spellCheck 建议/学习/忽略/系统词典 ----------

#[test]
fn p1_143_spellcheck_learn_ignore_and_suggestions() {
    let dir = TempDir::new("p1-143-spell");
    let prefs_path = dir.path("cfg/preferences.json");
    let mut s = Session::blank();
    s.load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "teh wrods heer"}),
    );

    // 基本扫描：teh 拼写错误必须带建议候选
    let v = ok(&mut s, "edit.spellCheck", json!({}));
    let issues = v["issues"].as_array().unwrap();
    let teh = issues
        .iter()
        .find(|i| i["word"] == "teh")
        .expect("teh 必须检出");
    assert_eq!(teh["suggestion"], "the");
    let candidates: Vec<&str> = teh["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(candidates.contains(&"the"), "候选列表必须含正确拼写");
    // 系统词典如实回报：有则给路径，无则说明原因，绝不假装
    let sysdict = &v["systemDictionary"];
    if sysdict["available"] == true {
        assert!(sysdict["path"].as_str().is_some());
    } else {
        assert!(sysdict["reason"].as_str().unwrap().len() > 10);
    }
    // 学习拼写：learn 后持久化，跨重启不再提示且可作候选来源
    ok(
        &mut s,
        "edit.spellCheck",
        json!({"action": "learn", "word": "wrods"}),
    );
    let v2 = ok(&mut s, "edit.spellCheck", json!({}));
    assert!(
        !v2["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["word"] == "wrods"),
        "学习后不再标记"
    );
    drop(s);
    // 全新会话（模拟重启）：学习词持久化保留
    let mut s2 = Session::blank();
    s2.load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let r2k = root(&mut s2, 0);
    ok(
        &mut s2,
        "topic.setTitle",
        json!({"topic": r2k, "title": "wrods tehy"}),
    );
    let v3 = ok(&mut s2, "edit.spellCheck", json!({}));
    assert!(
        !v3["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["word"] == "wrods"),
        "跨重启学习词生效"
    );
    // 忽略：ignore 后不提示
    ok(
        &mut s2,
        "edit.spellCheck",
        json!({"action": "ignore", "word": "tehy"}),
    );
    let v4 = ok(&mut s2, "edit.spellCheck", json!({}));
    assert!(
        !v4["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["word"] == "tehy"),
        "忽略后不提示"
    );
    // 学习词表参与候选：learn 过的正确词成为相近错词的候选
    ok(
        &mut s2,
        "edit.spellCheck",
        json!({"action": "learn", "word": "hello"}),
    );
    ok(
        &mut s2,
        "topic.setTitle",
        json!({"topic": r2k, "title": "helo"}),
    );
    let v5 = ok(&mut s2, "edit.spellCheck", json!({}));
    let helo = v5["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["word"] == "helo");
    if let Some(h) = helo {
        let sug: Vec<&str> = h["suggestions"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert!(sug.contains(&"hello"), "学习词必须参与候选生成：{sug:?}");
    } else {
        // 编辑距离 1 的学习词未被检出是行为缺口，直接失败
        panic!("helo 应检出为疑似拼写错误并给出 hello 候选");
    }
    // 非法输入拒绝
    assert!(
        run(
            &mut s2,
            "edit.spellCheck",
            json!({"action":"learn","word":"two words"})
        )
        .is_err()
    );
    assert!(
        run(
            &mut s2,
            "edit.spellCheck",
            json!({"action":"learn","word":""})
        )
        .is_err()
    );
}

// ---------- #144 edit.dictation 插入路径正确 ----------

#[test]
fn p1_144_dictation_insert_paths_and_honest_system_reporting() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "初稿"}),
    );
    // append/replace/child/note 四条插入路径都可撤销
    let v = ok(
        &mut s,
        "edit.dictation",
        json!({"topic": r, "text": "补充内容", "mode": "append"}),
    );
    assert_eq!(v["text"], "初稿 补充内容");
    // 系统集成如实回报：headless 下必须标注不可用，不得声称已接通系统能力
    assert_eq!(
        v["systemIntegration"]["dictationService"],
        "unavailable-headless"
    );
    assert_eq!(
        v["systemIntegration"]["emojiViewer"],
        "unavailable-headless"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        s.doc().topic(s.doc().sheets()[0].root).unwrap().title_str(),
        "初稿"
    );
    ok(
        &mut s,
        "edit.dictation",
        json!({"topic": r, "text": "整段替换", "mode": "replace"}),
    );
    assert_eq!(
        s.doc().topic(s.doc().sheets()[0].root).unwrap().title_str(),
        "整段替换"
    );
    ok(&mut s, "edit.undo", json!({}));
    // 表情符号文本经同一插入路径（系统表情检视器输入的字符就是普通文本）
    ok(
        &mut s,
        "edit.dictation",
        json!({"topic": r, "text": "😀", "mode": "append"}),
    );
    assert_eq!(
        s.doc().topic(s.doc().sheets()[0].root).unwrap().title_str(),
        "初稿 😀"
    );
    // 空文本拒绝且无修改
    let before = s.doc().clone();
    assert!(run(&mut s, "edit.dictation", json!({"topic": r, "text": "  "})).is_err());
    assert!(s.doc().content_eq(&before));
}

// ---------- #145 edit.writingTools AI 语义改写与诚实降级 ----------

#[test]
fn p1_145_writing_tools_full_modes_and_degraded_honesty() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "teh quick brown fox"}),
    );
    // 未配置 AI：proofread/concise 规则降级并明确标注 degraded
    let v = ok(
        &mut s,
        "edit.writingTools",
        json!({"topic": r, "mode": "proofread"}),
    );
    assert_eq!(v["degraded"], true, "未配置 AI 时必须明确降级标注");
    assert!(v["notice"].as_str().unwrap().contains("ai.provider"));
    assert_eq!(v["text"], "the quick brown fox");
    // 语义独占模式在未配置 AI 时明确拒绝而不是规则冒充
    for mode in [
        "rewrite",
        "friendly",
        "professional",
        "summary",
        "keyPoints",
        "list",
        "table",
        "compose",
    ] {
        let err = run(
            &mut s,
            "edit.writingTools",
            json!({"topic": r, "mode": mode}),
        );
        assert!(err.is_err(), "{mode} 未配置 AI 必须拒绝");
        let msg = format!("{:?}", err.unwrap_err());
        assert!(
            msg.contains("ai.provider") || msg.contains("AI"),
            "{mode} 错误必须指引配置：{msg}"
        );
    }
    ok(&mut s, "edit.undo", json!({}));
    // 配置 command 协议的本地 AI 替身：真实走 AI 路径，语义改写生效且可撤销
    let shim = TempDir::new("p1-145-ai");
    let shim_path = shim.path("fake-ai.sh");
    std::fs::write(
        &shim_path,
        "#!/bin/sh
cat >/dev/null
printf '%s\n' '{\"text\":\"改写后的正式文本\"}'
",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perm = std::fs::metadata(&shim_path).unwrap().permissions();
        perm.set_mode(0o755);
        std::fs::set_permissions(&shim_path, perm).unwrap();
    }
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "command",
            "command": "/bin/sh",
            "args": [shim_path]
        }),
    );
    let v2 = ok(
        &mut s,
        "edit.writingTools",
        json!({"topic": r, "mode": "professional"}),
    );
    assert_eq!(v2["degraded"], false);
    assert_eq!(v2["text"], "改写后的正式文本");
    assert_eq!(v2["ai"]["protocol"], "command");
    assert_eq!(
        s.doc().topic(s.doc().sheets()[0].root).unwrap().title_str(),
        "改写后的正式文本"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        s.doc().topic(s.doc().sheets()[0].root).unwrap().title_str(),
        "teh quick brown fox"
    );
    // 空模型返回必须拒绝且不修改
    std::fs::write(&shim_path, "#!/bin/sh\ncat >/dev/null\nprintf ''\n").unwrap();
    let before = s.doc().clone();
    assert!(
        run(
            &mut s,
            "edit.writingTools",
            json!({"topic": r, "mode": "rewrite"})
        )
        .is_err()
    );
    assert!(s.doc().content_eq(&before));
}

// ---------- #146 edit.autofill 系统语义与序列模式并存 ----------

#[test]
fn p1_146_autofill_profile_semantics_and_sequence_mode() {
    let dir = TempDir::new("p1-146-fill");
    let prefs_path = dir.path("cfg/preferences.json");
    let mut s = Session::blank();
    s.load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let r = root(&mut s, 0);
    let seed = add(&mut s, &r, "联系人");

    // 序列模式保留（target/pattern 参数驱动）
    let seq = ok(
        &mut s,
        "edit.autofill",
        json!({"topic": seed, "count": 3, "pattern": "auto"}),
    );
    assert_eq!(seq["count"], 3, "序列填充 count 输出");
    ok(&mut s, "edit.undo", json!({}));

    // 系统语义：profile 管理（存偏好持久化）
    let set = ok(
        &mut s,
        "edit.autofill",
        json!({
            "action": "saveProfile",
            "profile": {
                "kind": "contact",
                "name": "张三",
                "email": "zhangsan@example.com",
                "phone": "13800000000"
            }
        }),
    );
    assert_eq!(set["persisted"], true);
    // 填充联系人资料到主题
    let fill = ok(
        &mut s,
        "edit.autofill",
        json!({
            "action": "fill",
            "topic": seed,
            "profileKind": "contact"
        }),
    );
    assert!(fill["filled"].as_u64().unwrap() >= 1);
    let children: Vec<String> = {
        let key = s.doc().find(&seed).unwrap();
        s.doc()
            .topic(key)
            .unwrap()
            .children()
            .iter()
            .filter_map(|c| s.doc().topic(*c))
            .map(|t| t.title_str().to_string())
            .collect()
    };
    assert!(
        children.iter().any(|t| t.contains("张三")),
        "填充必须包含真实资料：{children:?}"
    );
    // 跨重启持久化
    drop(s);
    let mut s2 = Session::blank();
    s2.load_preferences(std::path::PathBuf::from(&prefs_path))
        .unwrap();
    let r2 = root(&mut s2, 0);
    let seed2 = add(&mut s2, &r2, "联系人二");
    let fill2 = ok(
        &mut s2,
        "edit.autofill",
        json!({
            "action": "fill",
            "topic": seed2,
            "profileKind": "contact"
        }),
    );
    assert!(
        fill2["filled"].as_u64().unwrap() >= 1,
        "跨重启 profile 必须仍在"
    );
    // 密码/信用卡类默认拒绝，除非显式 opt-in（安全语义）
    let denied = run(
        &mut s2,
        "edit.autofill",
        json!({
            "action": "saveProfile",
            "profile": {"kind": "password", "username": "u", "secret": "p"}
        }),
    );
    assert!(denied.is_err(), "密码类资料默认必须拒绝存储");
    let denied2 = run(
        &mut s2,
        "edit.autofill",
        json!({
            "action": "fill",
            "topic": seed2,
            "profileKind": "creditCard"
        }),
    );
    assert!(denied2.is_err(), "信用卡填充默认必须拒绝");
    // 系统授权接口如实回报：headless 不可用
    let cap = ok(&mut s2, "edit.autofill", json!({"action": "capabilities"}));
    assert_eq!(cap["systemAutofill"]["available"], false);
    assert!(cap["systemAutofill"]["reason"].as_str().unwrap().len() > 10);
}

// ---------- #39 import.otherMindMap 逐格式真实解包 ----------

fn count_relationships(s: &Session, sheet_index: usize) -> usize {
    s.doc().sheets()[sheet_index]
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

#[test]
fn p1_39_freemind_arrowlink_becomes_real_relationship() {
    let mm = r#"<?xml version="1.0"?>
<map version="1.0.1">
  <node TEXT="项目" ID="root1">
    <node TEXT="设计" ID="design">
      <arrowlink DESTINATION="dev"/>
    </node>
    <node TEXT="开发" ID="dev"/>
  </node>
</map>"#;
    let mut s = Session::blank();
    let v = ok(
        &mut s,
        "import.otherMindMap",
        json!({"text": mm, "format": "freemind"}),
    );
    assert_eq!(v["topics"], 3);
    assert_eq!(v["relationships"], 1, "arrowlink 必须建为真实关系线");
    assert_eq!(count_relationships(&s, 1), 1);
    // 端点确实是「设计」和「开发」
    let rel = s.doc().sheets()[1].extra["relationships"][0].clone();
    let sheet = &s.doc().sheets()[1];
    let titles: Vec<String> = s
        .doc()
        .walk(sheet.root)
        .filter_map(|k| s.doc().topic(k))
        .map(|t| (t.id.clone(), t.title_str().to_string()))
        .filter(|(id, _)| id == &rel["end1Id"] || id == &rel["end2Id"])
        .map(|(_, t)| t)
        .collect();
    assert!(
        titles.contains(&"设计".to_string()) && titles.contains(&"开发".to_string()),
        "端点必须是 arrowlink 两端主题：{titles:?}"
    );
    // 单事务可撤销
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
}

#[test]
fn p1_39_mindnode_plist_hierarchy_and_connections() {
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>mindmap</key>
  <dict>
    <key>title</key><string>计划</string>
    <key>nodeID</key><string>n1</string>
    <key>subnodes</key>
    <array>
      <dict>
        <key>title</key><string>调研</string>
        <key>nodeID</key><string>n2</string>
        <key>subnodes</key>
        <array>
          <dict><key>title</key><string>竞品分析</string><key>nodeID</key><string>n3</string></dict>
        </array>
      </dict>
      <dict><key>title</key><string>排期</string><key>nodeID</key><string>n4</string></dict>
    </array>
  </dict>
  <key>connections</key>
  <array>
    <dict><key>startNodeID</key><string>n2</string><key>endNodeID</key><string>n4</string></dict>
  </array>
</dict>
</plist>"#;
    let mut s = Session::blank();
    let v = ok(
        &mut s,
        "import.otherMindMap",
        json!({"text": plist, "format": "mindnode"}),
    );
    assert_eq!(v["topics"], 4, "plist 层级必须完整还原");
    assert_eq!(v["relationships"], 1);
    // 孙层级验证：竞品分析是调研的子主题而不是平铺
    let sheet = &s.doc().sheets()[1];
    let mut found_depth = 0usize;
    for key in s.doc().walk(sheet.root) {
        if let Some(t) = s.doc().topic(key)
            && t.title_str() == "竞品分析"
        {
            let parent = t.parent().and_then(|p| s.doc().topic(p));
            assert_eq!(
                parent.map(|p| p.title_str()),
                Some("调研"),
                "层级必须真实还原"
            );
            found_depth = 1;
        }
    }
    assert_eq!(found_depth, 1);
}

#[test]
fn p1_39_mindmanager_zip_document_xml_hierarchy_notes_relationships() {
    let document_xml = r#"<?xml version="1.0"?>
<ap:Map xmlns:ap="http://schemas.mindjet.com/MindManager/Application/2003" xmlns:cor="http://schemas.mindjet.com/MindManager/Core/2003">
  <ap:OneTopic>
    <ap:Topic OId="{A1}">
      <ap:Text PlainText="发布计划"/>
      <ap:SubTopics>
        <ap:Topic OId="{A2}">
          <ap:Text PlainText="测试"/>
          <ap:SubTopics>
            <ap:Topic OId="{A3}"><ap:Text PlainText="回归测试"/></ap:Topic>
          </ap:SubTopics>
        </ap:Topic>
        <ap:Topic OId="{A4}">
          <ap:Text PlainText="上线"/>
          <ap:Hyperlink Url="https://example.com/deploy"/>
        </ap:Topic>
      </ap:SubTopics>
    </ap:Topic>
  </ap:OneTopic>
  <ap:Relationships>
    <ap:Relationship>
      <ap:ConnectionGroup>
        <ap:Connection ap:Object1OId="{A2}" ap:Object2OId="{A4}"/>
      </ap:ConnectionGroup>
    </ap:Relationship>
  </ap:Relationships>
</ap:Map>"#;
    let mmap = stored_zip(&[
        ("Document.xml", document_xml.as_bytes()),
        ("META-INF/manifest.xml", b"<manifest/>"),
    ]);
    let dir = TempDir::new("p1-39-mmap");
    let mmap_path = dir.path("plan.mmap");
    std::fs::write(&mmap_path, &mmap).unwrap();
    let mut s = Session::blank();
    let v = ok(&mut s, "import.otherMindMap", json!({"path": mmap_path}));
    assert_eq!(v["topics"], 4, "MindManager 层级必须真实还原");
    assert_eq!(v["relationships"], 1, "Relationship 必须建为关系线");
    let sheet = &s.doc().sheets()[1];
    let mut regression_ok = false;
    let mut hyperlink_ok = false;
    for key in s.doc().walk(sheet.root) {
        if let Some(t) = s.doc().topic(key) {
            if t.title_str() == "回归测试" {
                let parent = t.parent().and_then(|p| s.doc().topic(p));
                regression_ok = parent.map(|p| p.title_str()) == Some("测试");
            }
            if t.title_str() == "上线" {
                hyperlink_ok = t.extra.get("href").and_then(Value::as_str)
                    == Some("https://example.com/deploy");
            }
        }
    }
    assert!(regression_ok, "三层嵌套必须还原");
    assert!(hyperlink_ok, "超链接必须还原");
}

#[test]
fn p1_39_json_tree_relationships_and_mindmeister() {
    let json_text = r#"{
        "root": {
            "id": "r0", "title": "路线图",
            "children": [
                {"id": "q1", "title": "一季度", "children": [{"id": "q1a", "title": "一月"}]},
                {"id": "q2", "title": "二季度"}
            ]
        },
        "relationships": [{"start": "q1a", "end": "q2"}]
    }"#;
    let mut s = Session::blank();
    let v = ok(
        &mut s,
        "import.otherMindMap",
        json!({"text": json_text, "format": "mindmeister"}),
    );
    assert_eq!(v["topics"], 4, "JSON 树层级必须真实还原");
    assert_eq!(v["relationships"], 1, "JSON 引用必须建为关系线");
    // 一月是一季度的子主题
    let sheet = &s.doc().sheets()[1];
    let mut nested_ok = false;
    for key in s.doc().walk(sheet.root) {
        if let Some(t) = s.doc().topic(key)
            && t.title_str() == "一月"
        {
            let parent = t.parent().and_then(|p| s.doc().topic(p));
            nested_ok = parent.map(|p| p.title_str()) == Some("一季度");
        }
    }
    assert!(nested_ok);
    // lighten zip 形态：map.json 打包
    let lighten_zip = stored_zip(&[("map.json", json_text.as_bytes())]);
    let dir = TempDir::new("p1-39-lighten");
    let path = dir.path("plan.lighten");
    std::fs::write(&path, &lighten_zip).unwrap();
    let mut s2 = Session::blank();
    let v2 = ok(&mut s2, "import.otherMindMap", json!({"path": path}));
    assert_eq!(v2["topics"], 4, "zip 内 JSON 必须解包还原");
    assert_eq!(v2["relationships"], 1);
}

#[test]
fn p1_39_unknown_structure_explicitly_refused_not_flattened() {
    let mut s = Session::blank();
    // 不可识别内容必须明确拒绝而不是拍扁成列表
    let err = run(
        &mut s,
        "import.otherMindMap",
        json!({"text": "some random plain text without structure", "format": "auto"}),
    );
    assert!(err.is_err(), "未识别结构必须拒绝");
    // emmx 空包结构必须明确拒绝
    let empty_zip = stored_zip(&[("random.bin", b"\x00\x01\x02")]);
    let dir = TempDir::new("p1-39-emmx");
    let path = dir.path("x.emmx");
    std::fs::write(&path, &empty_zip).unwrap();
    let err2 = run(&mut s, "import.otherMindMap", json!({"path": path}));
    assert!(err2.is_err(), "emmx 无法识别的内部结构必须明确报错");
    let msg = format!("{:?}", err2.unwrap_err());
    assert!(
        msg.contains("结构") || msg.contains("识别"),
        "错误必须说明原因：{msg}"
    );
}

// ---------- #45 import.customTheme xtheme zip 解包与字段保真 ----------

#[test]
fn p1_45_custom_theme_xtheme_zip_unpacks_resources_and_preserves_fields() {
    // 原版 .xtheme 是 zip 包：theme.json + 资源条目（背景/标记图）。
    // corpus 无原版样本（已核对 corpus/real 与 corpus/synthetic 均不含 .xtheme），
    // 结构按公开格式知识构造合成样本验证，字段保真未经原版确认如实标注。
    let theme_json = r##"{
        "id": "theme-custom-1",
        "title": "暮光",
        "theme": {
            "map": {"properties": {"svg:fill": "#1a1a2e"}},
            "centralTopic": {
                "properties": {"svg:fill": "#16213e", "fo:color": "#eaeaea"},
                "background": {"type": "bitmap", "xap:resources": "resources/bg.png"}
            },
            "customVendorField": {"nested": {"keep": [1, 2, 3]}}
        }
    }"##;
    let xtheme_zip = stored_zip(&[
        ("theme.json", theme_json.as_bytes()),
        ("resources/bg.png", b"png-bytes-bg"),
    ]);
    let dir = TempDir::new("p1-45-theme");
    let path = dir.path("dusk.xtheme");
    std::fs::write(&path, &xtheme_zip).unwrap();

    let mut s = Session::blank();
    let v = ok(
        &mut s,
        "import.customTheme",
        json!({"path": path, "apply": true}),
    );
    assert_eq!(v["applied"], true);
    // zip 内的资源字节必须真实迁入当前文档包（按重写后的引用逐字节验证）
    assert!(
        v["resourcesMigrated"].as_u64().unwrap() >= 1,
        "资源迁移计数"
    );
    // 未知字段（customVendorField）必须原样保留
    let sheet0 = &s.doc().sheets()[0];
    let theme = sheet0.extra.get("theme").expect("theme 必须应用到画布");
    assert_eq!(
        theme.pointer("/customVendorField/nested/keep"),
        Some(&json!([1, 2, 3])),
        "未知字段必须保真"
    );
    assert_eq!(
        theme.pointer("/map/properties/svg:fill"),
        Some(&json!("#1a1a2e")),
        "样式字段必须保真"
    );
    // 资源引用必须重写为新包内 URI，且解出的字节与源文件逐字节一致
    let bg_ref = theme
        .pointer("/centralTopic/background/xap:resources")
        .and_then(Value::as_str);
    let r = bg_ref.expect("背景资源引用必须保留");
    assert!(
        r.starts_with("xap:resources/"),
        "资源引用必须重写为包内 URI：{r}"
    );
    let entry_name = r.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry_name).unwrap().as_deref(),
        Some(b"png-bytes-bg".as_slice()),
        "迁入资源的字节必须与源逐字节一致"
    );
    // 导出往返保真：导出后主题字段无丢失
    let out_path = dir.path("roundtrip.xtheme");
    ok(
        &mut s,
        "export.customTheme",
        json!({"path": out_path, "overwrite": true}),
    );
    let roundtrip_bytes = std::fs::read(&out_path).unwrap();
    let roundtrip_text = if roundtrip_bytes.starts_with(b"PK\x03\x04") {
        let salvaged = mm_format_xmind::salvage_zip_entries(&roundtrip_bytes).unwrap();
        salvaged
            .entries
            .get("theme.json")
            .map(|b| String::from_utf8_lossy(b).to_string())
            .unwrap_or_default()
    } else {
        String::from_utf8_lossy(&roundtrip_bytes).to_string()
    };
    let rt: Value = serde_json::from_str(&roundtrip_text).unwrap();
    assert_eq!(
        rt.pointer("/theme/customVendorField/nested/keep")
            .or_else(|| rt.pointer("/customVendorField/nested/keep")),
        Some(&json!([1, 2, 3])),
        "往返保真：未知字段不能丢"
    );
}

#[test]
fn p1_45_custom_theme_plain_json_still_works() {
    let json_text = r##"{"title":"纯色","theme":{"map":{"properties":{"svg:fill":"#ffffff"}}}}"##;
    let mut s = Session::blank();
    let v = ok(&mut s, "import.customTheme", json!({"text": json_text}));
    assert_eq!(v["name"], "纯色");
    let theme = s.doc().sheets()[0].extra.get("theme").unwrap();
    assert_eq!(
        theme.pointer("/map/properties/svg:fill"),
        Some(&json!("#ffffff"))
    );
}

// ---------- #46 import.template 附件/扩展资源引用重写核对 ----------

#[test]
fn p1_46_template_rewrites_attachment_and_extension_resource_refs() {
    // 模板含包内附件（attachment-meta 扩展带 resource/entry 引用）与图片：
    // 导入后所有 xap: 引用都必须重写到新包内 URI 且字节真实存在。
    let dir = TempDir::new("p1-46-tmpl");
    let template_path = dir.path("tpl.xmind");
    // 先造一个带附件和图片的模板文档
    let mut maker = Session::blank();
    let mr = root(&mut maker, 0);
    let att = add(&mut maker, &mr, "附件主题");
    let doc_file = dir.path("docs.txt");
    std::fs::write(
        &doc_file,
        b"\xe9\x99\x84\xe4\xbb\xb6\xe5\xad\x97\xe8\x8a\x82\xe5\x86\x85\xe5\xae\xb9",
    )
    .unwrap();
    ok(
        &mut maker,
        "import.dragFile",
        json!({"parent": att, "path": doc_file, "mode": "attachment"}),
    );
    let pic = add(&mut maker, &mr, "图片主题");
    let png_file = dir.path("pic.png");
    std::fs::write(&png_file, b"image-bytes").unwrap();
    ok(
        &mut maker,
        "insert.localImage",
        json!({"topic": pic, "path": png_file}),
    );
    ok(&mut maker, "file.saveAs", json!({"path": template_path}));

    let mut s = Session::blank();
    let v = ok(&mut s, "import.template", json!({"path": template_path}));
    assert!(
        v["importedResources"].as_u64().unwrap() >= 2,
        "模板资源必须迁移"
    );
    // 导入的画布中，所有 xap: 引用都必须在当前包内可解出真实字节
    let sheet_idx = s.doc().sheets().len() - 1;
    let sheet = &s.doc().sheets()[sheet_idx];
    let mut refs: Vec<String> = Vec::new();
    for key in s.doc().walk(sheet.root) {
        if let Some(t) = s.doc().topic(key) {
            collect_xap_refs_map(&t.extra, &mut refs);
        }
    }
    assert!(!refs.is_empty(), "模板导入后必须存在资源引用");
    for r in &refs {
        let entry = r.strip_prefix("xap:").unwrap_or(r);
        assert!(
            s.package().entry_bytes(entry).ok().flatten().is_some(),
            "引用 {r} 必须在包内解出真实字节（悬空引用禁止）"
        );
    }
}

fn collect_xap_refs_map(obj: &serde_json::Map<String, Value>, out: &mut Vec<String>) {
    for x in obj.values() {
        collect_xap_refs(x, out);
    }
}

fn collect_xap_refs(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) if s.starts_with("xap:") => out.push(s.clone()),
        Value::Array(arr) => arr.iter().for_each(|x| collect_xap_refs(x, out)),
        Value::Object(obj) => obj.values().for_each(|x| collect_xap_refs(x, out)),
        _ => {}
    }
}

// ---------- #43 import.textBundle 嵌套资源与引用重写核对 ----------

#[test]
fn p1_43_textbundle_nested_assets_and_reference_rewrite() {
    // 嵌套 assets 子目录引用必须正确映射（不是只按文件名拍平）
    let dir = TempDir::new("p1-43-tb");
    let bundle = dir.path("doc.textbundle");
    std::fs::create_dir_all(format!("{bundle}/assets/diagrams")).unwrap();
    std::fs::write(
        format!("{bundle}/text.md"),
        "# 规格\n\n- 概览 ![架构](assets/diagrams/arch.png)\n- 详情见附件\n",
    )
    .unwrap();
    std::fs::write(
        format!("{bundle}/assets/diagrams/arch.png"),
        b"arch-png-bytes",
    )
    .unwrap();
    std::fs::write(format!("{bundle}/assets/spec.pdf"), b"pdf-bytes").unwrap();

    let mut s = Session::blank();
    let v = ok(&mut s, "import.textBundle", json!({"path": bundle}));
    assert_eq!(v["importedAssets"], 2, "嵌套资源也必须迁入");
    // 引用了嵌套路径 assets/diagrams/arch.png 的主题必须绑定包内图片且字节可解
    let sheet = &s.doc().sheets()[1];
    let mut image_ok = false;
    for key in s.doc().walk(sheet.root) {
        if let Some(t) = s.doc().topic(key)
            && t.title_str().contains("概览")
        {
            let src = t
                .extra
                .get("image")
                .and_then(|i| i.get("src"))
                .and_then(Value::as_str);
            if let Some(src) = src {
                let entry = src.strip_prefix("xap:").unwrap();
                assert_eq!(
                    s.package().entry_bytes(entry).unwrap().as_deref(),
                    Some(b"arch-png-bytes".as_slice()),
                    "嵌套资源引用必须解出真实字节"
                );
                image_ok = true;
            }
        }
    }
    assert!(image_ok, "嵌套 assets 引用必须绑定为包内图片");
}

// ---------- #49 import.pasteContent 图像真实打包 ----------

#[test]
fn p1_49_paste_content_packages_image_bytes_not_just_reference() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    // data URI 形式的剪贴板图像必须解包为包内资源字节，而不是把 data: 串塞进 src
    let png_data_uri = "data:image/png;base64,aW1hZ2UtYnl0ZXM=";
    let v = ok(
        &mut s,
        "import.pasteContent",
        json!({"parent": r, "image": png_data_uri}),
    );
    assert_eq!(v["count"], 1);
    let created = v["created"][0].as_str().unwrap().to_string();
    let key = s.doc().find(&created).unwrap();
    let src = s
        .doc()
        .topic(key)
        .unwrap()
        .extra
        .get("image")
        .and_then(|i| i.get("src"))
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    assert!(
        src.starts_with("xap:resources/"),
        "data URI 必须打包为包内资源而不是裸引用：{src}"
    );
    let entry = src.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry).unwrap().as_deref(),
        Some(b"image-bytes".as_slice()),
        "打包字节必须与剪贴板图像逐字节一致"
    );
    // 本地文件路径图像同样打包
    let dir = TempDir::new("p1-49-clip");
    let img_path = dir.path("shot.png");
    std::fs::write(&img_path, b"shot-bytes").unwrap();
    let v2 = ok(
        &mut s,
        "import.pasteContent",
        json!({"parent": r, "image": img_path}),
    );
    let created2 = v2["created"][0].as_str().unwrap().to_string();
    let key2 = s.doc().find(&created2).unwrap();
    let src2 = s
        .doc()
        .topic(key2)
        .unwrap()
        .extra
        .get("image")
        .and_then(|i| i.get("src"))
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    assert!(
        src2.starts_with("xap:resources/"),
        "本地文件图像必须打包：{src2}"
    );
    // http(s) 远程图保持引用不打包（引擎不联网）
    let v3 = ok(
        &mut s,
        "import.pasteContent",
        json!({"parent": r, "image": "https://example.com/pic.png"}),
    );
    let created3 = v3["created"][0].as_str().unwrap().to_string();
    let key3 = s.doc().find(&created3).unwrap();
    let src3 = s
        .doc()
        .topic(key3)
        .unwrap()
        .extra
        .get("image")
        .and_then(|i| i.get("src"))
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    assert_eq!(src3, "https://example.com/pic.png", "远程图保持引用");
}

// ---------- #44 import.word 复杂文档层级映射核对 ----------

#[test]
fn p1_44_word_complex_document_hierarchy_mapping() {
    // 复杂文档：多级标题混排 + 列表 + 表格——验证层级映射规则并如实记录未覆盖项
    let dir = TempDir::new("p1-44-docx");
    let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>年度报告</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>第一章 概述</w:t></w:r></w:p>
<w:p><w:r><w:t>本章介绍背景。</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>1.1 目标</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>列表项甲</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>子项甲一</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>第二章 数据</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>表头A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>表头B</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>甲1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>甲2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
    let docx = stored_zip(&[
        ("word/document.xml", document_xml.as_bytes()),
        ("[Content_Types].xml", br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#),
    ]);
    let path = dir.path("report.docx");
    std::fs::write(&path, &docx).unwrap();
    let mut s = Session::blank();
    let v = ok(&mut s, "import.word", json!({"path": path}));
    let sheet = &s.doc().sheets()[1];
    let mut titles: Vec<(String, usize)> = Vec::new();
    fn walk_depth(
        s: &Session,
        key: mm_model::TopicKey,
        depth: usize,
        out: &mut Vec<(String, usize)>,
    ) {
        if let Some(t) = s.doc().topic(key) {
            out.push((t.title_str().to_string(), depth));
            for c in t.children() {
                walk_depth(s, *c, depth + 1, out);
            }
        }
    }
    walk_depth(&s, sheet.root, 0, &mut titles);
    let find_depth = |needle: &str| -> Option<usize> {
        titles
            .iter()
            .find(|(t, _)| t.contains(needle))
            .map(|(_, d)| *d)
    };
    // 标题层级：第一章深度 1，1.1 深度 2（根为 Title 或文件名）
    assert_eq!(find_depth("第一章"), Some(1), "Heading1 深度：{titles:?}");
    assert_eq!(find_depth("1.1 目标"), Some(2), "Heading2 深度：{titles:?}");
    // 列表嵌套：子项在列表项之下
    let ia = find_depth("列表项甲");
    let sub = find_depth("子项甲一");
    assert!(ia.is_some() && sub.is_some(), "列表项必须导入：{titles:?}");
    assert!(
        sub.unwrap() > ia.unwrap(),
        "ilvl 嵌套必须体现在层级：{titles:?}"
    );
    // 表格单元格必须有明确映射策略：成为主题且如实汇报表格处理
    assert!(
        v["tableCells"].as_u64().unwrap_or(0) >= 4 || v["tables"].as_u64().unwrap_or(0) >= 1,
        "表格必须如实统计处理情况：{v}"
    );
}
