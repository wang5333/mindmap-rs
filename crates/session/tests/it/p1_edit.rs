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
        conflicts.iter().any(|c| *c == "edit.redo"),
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
