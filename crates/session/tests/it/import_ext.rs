use super::*;

#[test]
fn security_prompt_classifies_risks_and_trusts_targets() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "外部链接");
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": child, "url": "https://example.com/docs" }),
    );

    let check = ok(&mut s, "file.securityPrompt", json!({ "topic": child }));
    assert_eq!(check["kind"], "externalWeb");
    assert_eq!(check["requiresPrompt"], true);

    let trusted = ok(
        &mut s,
        "file.securityPrompt",
        json!({ "topic": child, "trust": true }),
    );
    assert_eq!(trusted["trusted"], true);
    assert_eq!(trusted["requiresPrompt"], false);

    let exec = ok(
        &mut s,
        "file.securityPrompt",
        json!({ "target": "/tmp/run.sh" }),
    );
    assert_eq!(exec["kind"], "executable");
    assert_eq!(exec["risk"], "high");

    ok(
        &mut s,
        "file.securityPrompt",
        json!({ "clearTrusted": true }),
    );
    assert_eq!(
        ok(&mut s, "file.securityPrompt", json!({ "topic": child }))["requiresPrompt"],
        true
    );
}

#[test]
fn import_other_mindmap_textbundle_and_word_with_undo_redo() {
    let dir = TempDir::new("import-ext");
    let mut s = Session::blank();

    // import.otherMindMap (JSON 格式如 MindMeister)
    let other = ok(
        &mut s,
        "import.otherMindMap",
        json!({
            "format": "mindmeister",
            "title": "外部导图",
            "text": r#"{"title":"根节点","children":[{"title":"分支一"},{"title":"分支二"}]}"#
        }),
    );
    assert_eq!(other["sheetIndex"], 1);
    assert_eq!(other["topics"], 3);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().sheets().len(), 2);

    // import.textBundle（先导出再导入）
    let tb_path = dir.path("note.textbundle");
    ok(&mut s, "export.textBundle", json!({ "path": tb_path }));
    let tb = ok(&mut s, "import.textBundle", json!({ "path": tb_path }));
    assert_eq!(tb["sheetIndex"], 2);
    assert!(tb["topics"].as_u64().unwrap() >= 1);

    // import.word（先导出 .docx 再导入）
    let docx_path = dir.path("outline.docx");
    ok(
        &mut s,
        "export.word",
        json!({ "path": docx_path, "sheet": 1 }),
    );
    let word = ok(&mut s, "import.word", json!({ "path": docx_path }));
    assert_eq!(word["sheetIndex"], 3);
    assert!(word["topics"].as_u64().unwrap() >= 2);

    // 只读文件拒绝导入
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "import.word", json!({ "path": docx_path }))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

#[test]
fn custom_theme_export_import_and_template_import() {
    let dir = TempDir::new("theme-template");
    let xtheme_path = dir.path("ocean.xtheme");
    let xmt_path = dir.path("sample.xmt");

    let mut s = Session::blank();
    ok(&mut s, "map.background", json!({ "palette": "bay" }));
    let exported = ok(
        &mut s,
        "export.customTheme",
        json!({ "path": xtheme_path, "title": "海湾自定义" }),
    );
    assert!(exported["bytes"].as_u64().unwrap() > 10);

    let mut target = Session::blank();
    let imported = ok(
        &mut target,
        "import.customTheme",
        json!({ "path": xtheme_path }),
    );
    assert_eq!(imported["applied"], true);
    assert_eq!(imported["name"], "海湾自定义");
    assert!(sheet_field(&target, 0, "theme").is_some());
    ok(&mut target, "edit.undo", json!({}));
    assert!(sheet_field(&target, 0, "theme").is_none());

    // 保存一个 .xmt 模板并导入
    let r = root(&mut s, 0);
    add(&mut s, &r, "模板分支");
    ok(&mut s, "file.saveAs", json!({ "path": xmt_path }));
    let tmpl = ok(
        &mut target,
        "import.template",
        json!({ "path": xmt_path, "title": "来自模板" }),
    );
    assert_eq!(tmpl["sheets"].as_array().unwrap().len(), 1);
    assert_eq!(target.doc().sheets().len(), 2);
    ok(&mut target, "edit.undo", json!({}));
    assert_eq!(target.doc().sheets().len(), 1);
}

#[test]
fn drag_file_drag_folder_and_paste_content_undo_redo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let f = ok(
        &mut s,
        "import.dragFile",
        json!({ "parent": r, "path": "/tmp/demo-report.pdf", "mode": "attachment" }),
    );
    assert!(f["href"].as_str().unwrap().starts_with("file:///"));
    assert_eq!(f["mode"], "attachment");

    // P1 #48 审计要求引擎验证真实目录：改用真实存在的临时目录（原 /tmp/project-docs 并不存在）。
    let folder = TempDir::new("project-docs");
    let d = ok(
        &mut s,
        "import.dragFolder",
        json!({ "parent": r, "path": folder.path("") }),
    );
    assert!(d["href"].as_str().unwrap().ends_with('/'));

    let pasted = ok(
        &mut s,
        "import.pasteContent",
        json!({
            "parent": r,
            "text": "需求收集\n  用户访谈\n  竞品调研\n开发测试",
            "image": "https://example.com/pic.png"
        }),
    );
    assert_eq!(pasted["count"], 4);
    let before_undo = s.doc().live_count();
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().live_count(), before_undo - 4);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().live_count(), before_undo);
}

#[test]
fn p1_word_other_mindmap_textbundle_template_updates_recent_and_properties() {
    let dir = TempDir::new("p1-batch1");

    // 1) #44 import.word：自导出 3 主题（根->子->孙）回读精确还原 3 主题且层级一致
    let mut w_src = Session::blank_seeded(701);
    let wr = root(&mut w_src, 0);
    ok(
        &mut w_src,
        "topic.setTitle",
        json!({ "topic": wr, "title": "产品规划" }),
    );
    let wc = add(&mut w_src, &wr, "核心模块");
    let _wgc = add(&mut w_src, &wc, "离线引擎");
    let docx_path = dir.path("plan.docx");
    ok(&mut w_src, "export.word", json!({ "path": docx_path }));

    let mut w_dst = Session::blank_seeded(702);
    let w_imp = ok(&mut w_dst, "import.word", json!({ "path": docx_path }));
    assert_eq!(
        w_imp["topics"], 3,
        "自导出 3 主题回读必须精确为 3 主题而非 4 主题"
    );
    let imported_sheet = &w_dst.doc().sheets()[1];
    let root_node = w_dst.doc().topic(imported_sheet.root).unwrap();
    assert_eq!(root_node.title_str(), "产品规划");
    assert_eq!(root_node.children().len(), 1);
    let child_node = w_dst.doc().topic(root_node.children()[0]).unwrap();
    assert_eq!(child_node.title_str(), "核心模块");
    assert_eq!(child_node.children().len(), 1);
    let grand_node = w_dst.doc().topic(child_node.children()[0]).unwrap();
    assert_eq!(grand_node.title_str(), "离线引擎");

    // 2) #39 import.otherMindMap：MindManager 嵌套 XML 与树形 JSON 均保留多层层级而非扁平拍平
    let mmap_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Map>
  <OneTopic>
    <Topic>
      <Text PlainText="架构总览"/>
      <SubTopics>
        <Topic>
          <Text PlainText="存储层"/>
          <SubTopics>
            <Topic><Text PlainText="内容寻址"/></Topic>
          </SubTopics>
        </Topic>
      </SubTopics>
    </Topic>
  </OneTopic>
</Map>"#;
    let mm_res = ok(
        &mut w_dst,
        "import.otherMindMap",
        json!({ "format": "mindmanager", "text": mmap_xml }),
    );
    assert_eq!(mm_res["topics"], 3);
    let mm_root = w_dst.doc().topic(w_dst.doc().sheets()[2].root).unwrap();
    assert_eq!(mm_root.title_str(), "架构总览");
    assert_eq!(mm_root.children().len(), 1);
    let mm_child = w_dst.doc().topic(mm_root.children()[0]).unwrap();
    assert_eq!(mm_child.title_str(), "存储层");
    assert_eq!(mm_child.children().len(), 1);

    let json_mind =
        r#"{"title":"知识库","children":[{"title":"工程","children":[{"title":"Rust"}]}]}"#;
    let jm_res = ok(
        &mut w_dst,
        "import.otherMindMap",
        json!({ "format": "mindmeister", "text": json_mind }),
    );
    assert_eq!(jm_res["topics"], 3);
    let jm_root = w_dst.doc().topic(w_dst.doc().sheets()[3].root).unwrap();
    assert_eq!(jm_root.children().len(), 1);
    let jm_child = w_dst.doc().topic(jm_root.children()[0]).unwrap();
    assert_eq!(jm_child.children().len(), 1);

    // 3) #59 export.textBundle & #43 import.textBundle：资源 assets/ 完整往返并嵌入包内
    let mut tb_src = Session::blank_seeded(703);
    let tr = root(&mut tb_src, 0);
    let tc = add(&mut tb_src, &tr, "资料附件");
    let att_file = dir.path("brief.txt");
    std::fs::write(&att_file, b"textbundle-asset-payload").unwrap();
    ok(
        &mut tb_src,
        "insert.attachment",
        json!({ "topic": tc, "path": att_file }),
    );
    let pack_path = dir.path("with-assets.textpack");
    let exp_tb = ok(
        &mut tb_src,
        "export.textBundle",
        json!({ "path": pack_path }),
    );
    assert_eq!(exp_tb["assetsCount"], 1);

    let mut tb_dst = Session::blank_seeded(704);
    let imp_tb = ok(
        &mut tb_dst,
        "import.textBundle",
        json!({ "path": pack_path }),
    );
    assert_eq!(imp_tb["importedAssets"], 1);

    // 4) #46 import.template：保留样式、资源、xmind:# 内部链接与关系线
    let mut tmpl_src = Session::blank_seeded(705);
    let sr = root(&mut tmpl_src, 0);
    let sa = add(&mut tmpl_src, &sr, "起点");
    let sb = add(&mut tmpl_src, &sr, "终点");
    ok(
        &mut tmpl_src,
        "insert.attachment",
        json!({ "topic": sa, "path": att_file }),
    );
    ok(
        &mut tmpl_src,
        "insert.topicLink",
        json!({ "topic": sb, "target": sa }),
    );
    ok(&mut tmpl_src, "rel.add", json!({ "topic": [sa, sb] }));
    let xmt_path = dir.path("rich-template.xmt");
    ok(&mut tmpl_src, "file.saveAs", json!({ "path": xmt_path }));

    let mut tmpl_dst = Session::blank_seeded(706);
    let imp_tmpl = ok(
        &mut tmpl_dst,
        "import.template",
        json!({ "path": xmt_path }),
    );
    assert_eq!(imp_tmpl["importedResources"], 1);
    assert_eq!(imp_tmpl["relationships"], 1);
    let new_sheet = &tmpl_dst.doc().sheets()[1];
    let new_children = tmpl_dst.doc().topic(new_sheet.root).unwrap().children();
    let new_sa_id = tmpl_dst.doc().topic(new_children[0]).unwrap().id.clone();
    let new_sb_href = tmpl_dst
        .doc()
        .topic(new_children[1])
        .unwrap()
        .extra
        .get("href")
        .and_then(Value::as_str)
        .unwrap();
    assert_eq!(new_sb_href, format!("xmind:#{new_sa_id}"));

    // 5) #6 app.checkForUpdates：读取真实更新清单并按 SemVer 判定有新版本，坏路径报错
    let manifest_file = dir.path("updates.json");
    std::fs::write(
        &manifest_file,
        r#"{"stable":{"version":"9.9.9","notes":"重大更新","downloadUrl":"https://example.org/dl"}}"#,
    )
    .unwrap();
    let upd = ok(
        &mut tmpl_dst,
        "app.checkForUpdates",
        json!({ "channel": "stable", "manifestPath": manifest_file }),
    );
    assert_eq!(upd["updateAvailable"], true);
    assert_eq!(upd["latestVersion"], "9.9.9");
    assert_eq!(upd["checkedRemote"], true);
    assert!(
        run(
            &mut tmpl_dst,
            "app.checkForUpdates",
            json!({ "manifestPath": dir.path("missing-manifest.json") })
        )
        .is_err()
    );

    // 6) #22 file.openRecent 跨会话持久化与失效清理 + #36 file.properties 真实版本数
    let store_dir = dir.path("persist-store");
    let doc_a = dir.path("recent-a.xmind");
    let doc_b = dir.path("recent-b.xmind");
    ok(&mut tmpl_dst, "file.saveAs", json!({ "path": doc_a }));
    ok(&mut tmpl_dst, "file.saveAs", json!({ "path": doc_b }));
    tmpl_dst
        .set_cloud_store_root(std::path::PathBuf::from(&store_dir))
        .unwrap();
    ok(
        &mut tmpl_dst,
        "file.open",
        json!({ "path": doc_a, "discardChanges": true }),
    );
    ok(
        &mut tmpl_dst,
        "file.open",
        json!({ "path": doc_b, "discardChanges": true }),
    );

    std::fs::remove_file(&doc_a).unwrap();
    let mut fresh = Session::blank_seeded(707);
    let rec = ok(
        &mut fresh,
        "file.openRecent",
        json!({ "storeDir": store_dir }),
    );
    assert_eq!(rec["paths"].as_array().unwrap().len(), 2);
    assert_eq!(rec["missingCount"], 1);
    let pruned = ok(
        &mut fresh,
        "file.openRecent",
        json!({ "storeDir": store_dir, "pruneMissing": true }),
    );
    assert_eq!(pruned["prunedCount"], 1);
    assert_eq!(pruned["paths"].as_array().unwrap().len(), 1);

    // #36 file.properties 真实汇报 versionCount 与 resourceCount
    ok(
        &mut tmpl_dst,
        "file.versionHistory",
        json!({ "action": "create", "label": "版本一", "storeDir": store_dir }),
    );
    ok(
        &mut tmpl_dst,
        "file.versionHistory",
        json!({ "action": "create", "label": "版本二", "storeDir": store_dir }),
    );
    let props = ok(&mut tmpl_dst, "file.properties", json!({}));
    assert_eq!(props["versionCount"], 2);
    assert!(props["resourceCount"].as_u64().unwrap() >= 1);
}
