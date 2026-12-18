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

    let d = ok(
        &mut s,
        "import.dragFolder",
        json!({ "parent": r, "path": "/tmp/project-docs" }),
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
