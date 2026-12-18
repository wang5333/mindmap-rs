use super::*;

fn resource_package(content: &str) -> Vec<u8> {
    stored_zip(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/data.bin":{}}}"#,
        ),
        ("resources/data.bin", b"\0\xff\n"),
    ])
}

#[test]
fn save_attachment_preserves_bytes_and_refuses_source_and_implicit_overwrites() {
    let dir = TempDir::new("attachment");
    let src = dir.path("source.xmind");
    let original =
        resource_package(r#"[{"id":"s","rootTopic":{"id":"r","href":"xap:resources/data.bin"}}]"#);
    std::fs::write(&src, &original).unwrap();
    let mut s = Session::open(PathBuf::from(&src).as_path()).unwrap();
    let path = dir.path("另存.bin");
    let cmd = "export.saveAttachment";
    std::fs::write(&path, b"before").unwrap();
    assert!(run(&mut s, cmd, json!({"topic":"r","path":path})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"before");
    assert!(
        run(
            &mut s,
            cmd,
            json!({"topic":"r","path":src,"overwrite":true})
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&src).unwrap(), original);
    assert_eq!(
        ok(
            &mut s,
            cmd,
            json!({"topic":"r","path":path,"overwrite":true})
        )["bytes"],
        3
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\xff\n");
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn save_attachment_rejects_links_and_missing_resources_before_writing() {
    let dir = TempDir::new("attachment-errors");
    let path = dir.path("out");
    for href in [
        "file:///tmp/a",
        "https://example.org",
        "xap:content.json",
        "xap:resources/../content.json",
        "xap:resources/missing",
    ] {
        let mut s = from_root(&json!({"id":"r","href":href}).to_string());
        assert!(
            run(
                &mut s,
                "export.saveAttachment",
                json!({"topic":"r","path":path})
            )
            .is_err()
        );
        assert!(!PathBuf::from(&path).exists());
    }
}

#[test]
fn save_topic_image_uses_src_only_and_never_follows_external_urls() {
    let dir = TempDir::new("topic-image");
    let cmd = "export.saveTopicImage";
    let path = dir.path("image.bin");
    for image in [
        json!({"src":"https://example.org/a.png"}),
        json!({"src":"xap:resources/data.bin","isMathJaxImage":true}),
        json!({"src":"xap:content.json"}),
        Value::Null,
    ] {
        let mut s=Session::from_bytes(resource_package(&json!([{"id":"s","rootTopic":{"id":"r","href":"xap:resources/data.bin","image":image}}]).to_string())).unwrap();
        assert!(run(&mut s, cmd, json!({"topic":"r","path":path})).is_err());
        assert!(!PathBuf::from(&path).exists());
    }
    let mut s=Session::from_bytes(resource_package(r#"[{"id":"s","rootTopic":{"id":"r","href":"xap:resources/other","image":{"src":"xap:resources/data.bin","width":2}}}]"#)).unwrap();
    assert_eq!(
        ok(&mut s, cmd, json!({"topic":"r","path":path}))["entry"],
        "resources/data.bin"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\xff\n");
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn remove_attachment_undo_redo_and_save_keep_shared_bytes_and_other_fields() {
    let mut s=Session::from_bytes(resource_package(r#"[{"id":"s","rootTopic":{"id":"r","href":"xap:resources/data.bin","unknown":{"a":1},"children":{"attached":[{"id":"a","href":"xap:resources/data.bin"}]}}}]"#)).unwrap();
    let before = s.doc().clone();
    let args = json!({"topic":"r"});
    assert_eq!(
        ok(&mut s, "attachment.remove", args.clone())["changed"],
        true
    );
    assert_eq!(field(&s, "r", "href"), None);
    assert!(run(&mut s, "attachment.remove", args).is_err());
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    assert!(!s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    let dir = TempDir::new("remove-attachment");
    let path = dir.path("copy.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let saved = Session::open(PathBuf::from(path).as_path()).unwrap();
    assert_eq!(field(&saved, "r", "href"), None);
    assert_eq!(field(&saved, "r", "unknown"), Some(json!({"a":1})));
    assert_eq!(
        field(&saved, "a", "href"),
        Some(json!("xap:resources/data.bin"))
    );
    assert_eq!(
        saved
            .package()
            .entry_bytes("resources/data.bin")
            .unwrap()
            .unwrap(),
        b"\0\xff\n"
    );
}

#[test]
fn remove_attachment_refuses_unrecognized_references() {
    for href in [
        "https://example.org",
        "xmind:#a",
        "file:///a",
        "xap:other/data",
        "xap:resources/../a",
    ] {
        let mut s = from_root(&json!({"id":"r","href":href}).to_string());
        assert!(run(&mut s, "attachment.remove", json!({"topic":"r"})).is_err());
        assert_eq!(field(&s, "r", "href"), Some(json!(href)));
        assert!(!s.can_undo() && !s.is_dirty());
    }
}

#[test]
fn preview_real_png() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind");
    let mut s = Session::open(&path).unwrap();
    let id = "a5ffd21b-2fda-4dd4-8a64-6490a9aaa46d";
    let val = ok(&mut s, "image.preview", json!({"topic": id}));
    assert!(val.get("entry").is_some());
    assert!(val.get("dataUrl").is_some());
    let url = val["dataUrl"].as_str().unwrap();
    assert!(!s.is_dirty() && !s.can_undo());
    assert!(url.starts_with("data:image/png;base64,"));
}

#[test]
fn preview_invalid_resource() {
    let pkg = resource_package(
        &json!([{"id":"s","rootTopic":{"id":"r","image":{"src":"xap:resources/data.bin"}}}])
            .to_string(),
    );
    let mut s = Session::from_bytes(pkg).unwrap();
    // 资源 xap:resources/data.bin 内容无效（非 PNG/JPEG 魔数）
    let result = run(&mut s, "image.preview", json!({"topic": "r"}));
    assert!(result.is_err());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn save_equation_exports_mathjax_image_only_and_guards_overwrite() {
    let dir = TempDir::new("save-equation");
    let cmd = "export.saveEquation";
    let path = dir.path("eq.svg");

    // 拒绝普通图片、非包内链接、路径穿越和空 image
    for image in [
        json!({"src":"xap:resources/data.bin"}),
        json!({"src":"xap:resources/data.bin","isMathJaxImage":false}),
        json!({"src":"file:///tmp/eq.svg","isMathJaxImage":true}),
        json!({"src":"xap:content.json","isMathJaxImage":true}),
        json!({"src":"xap:resources/../content.json","isMathJaxImage":true}),
        json!({"src":"xap:resources/missing.svg","isMathJaxImage":true}),
        Value::Null,
    ] {
        let pkg =
            resource_package(&json!([{"id":"s","rootTopic":{"id":"r","image":image}}]).to_string());
        let mut s = Session::from_bytes(pkg).unwrap();
        assert!(run(&mut s, cmd, json!({"topic":"r","path":path})).is_err());
        assert!(!PathBuf::from(&path).exists());
    }

    // 正常导出 isMathJaxImage: true，并校验覆盖保护与禁止覆盖源文件
    let src = dir.path("eq-source.xmind");
    let original = resource_package(
        r#"[{"id":"s","rootTopic":{"id":"r","image":{"src":"xap:resources/data.bin","isMathJaxImage":true}}}]"#,
    );
    std::fs::write(&src, &original).unwrap();
    let mut s = Session::open(PathBuf::from(&src).as_path()).unwrap();

    let res = ok(&mut s, cmd, json!({"topic":"r","path":path}));
    assert_eq!(res["entry"], "resources/data.bin");
    assert_eq!(res["bytes"], 3);
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\xff\n");
    assert!(!s.is_dirty() && !s.can_undo());

    // 隐式覆盖拒绝
    std::fs::write(&path, b"keep").unwrap();
    assert!(run(&mut s, cmd, json!({"topic":"r","path":path})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");

    // 禁止覆盖当前导图
    assert!(
        run(
            &mut s,
            cmd,
            json!({"topic":"r","path":src,"overwrite":true})
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&src).unwrap(), original);

    // 显式 overwrite=true 成功
    ok(
        &mut s,
        cmd,
        json!({"topic":"r","path":path,"overwrite":true}),
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\xff\n");
}

#[test]
fn save_audio_exports_audionotes_resource_and_guards_overwrite() {
    let dir = TempDir::new("save-audio");
    let cmd = "export.saveAudio";
    let path = dir.path("note.m4a");

    // 拒绝非 audionotes 扩展、空 resourceRefs、非包内路径、路径穿越和缺失资源
    for extensions in [
        json!([]),
        json!([{"provider":"org.xmind.ui.other","resourceRefs":["xap:resources/data.bin"]}]),
        json!([{"provider":"org.xmind.ui.audionotes","resourceRefs":[]}]),
        json!([{"provider":"org.xmind.ui.audionotes","resourceRefs":["file:///tmp/a.m4a"]}]),
        json!([{"provider":"org.xmind.ui.audionotes","resourceRefs":["xap:resources/../content.json"]}]),
        json!([{"provider":"org.xmind.ui.audionotes","resourceRefs":["xap:resources/missing.m4a"]}]),
    ] {
        let pkg = resource_package(
            &json!([{"id":"s","rootTopic":{"id":"r","extensions":extensions}}]).to_string(),
        );
        let mut s = Session::from_bytes(pkg).unwrap();
        assert!(run(&mut s, cmd, json!({"topic":"r","path":path})).is_err());
        assert!(!PathBuf::from(&path).exists());
    }

    // 正常导出 audionotes 的 resourceRefs[0]，并验证覆盖保护和禁止覆盖当前导图
    let src = dir.path("audio-source.xmind");
    let original = resource_package(
        r#"[{"id":"s","rootTopic":{"id":"r","extensions":[{"provider":"org.xmind.ui.audionotes","content":{},"resourceRefs":["xap:resources/data.bin"]}]}}]"#,
    );
    std::fs::write(&src, &original).unwrap();
    let mut s = Session::open(PathBuf::from(&src).as_path()).unwrap();

    let res = ok(&mut s, cmd, json!({"topic":"r","path":path}));
    assert_eq!(res["entry"], "resources/data.bin");
    assert_eq!(res["bytes"], 3);
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\xff\n");
    assert!(!s.is_dirty() && !s.can_undo());

    std::fs::write(&path, b"keep").unwrap();
    assert!(run(&mut s, cmd, json!({"topic":"r","path":path})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");

    assert!(
        run(
            &mut s,
            cmd,
            json!({"topic":"r","path":src,"overwrite":true})
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&src).unwrap(), original);

    ok(
        &mut s,
        cmd,
        json!({"topic":"r","path":path,"overwrite":true}),
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\xff\n");
}

#[test]
fn remove_sticker_image_clears_image_and_equation_with_undo_redo() {
    // 1. 普通图片/贴纸移除，保留其他字段与包内共享资源
    let pkg = resource_package(
        r#"[{"id":"s","rootTopic":{"id":"r","title":"根","unknown":{"k":1},"image":{"src":"xap:resources/data.bin","width":120},"children":{"attached":[{"id":"eq","title":"公式","image":{"src":"xap:resources/data.bin","isMathJaxImage":true},"extensions":[{"provider":"org.xmind.ui.mathJax","content":{"content":"E=mc^2"}},{"provider":"org.xmind.ui.keep","content":{"v":1}}]},{"id":"plain","title":"纯文本"}]}}}]"#,
    );
    let mut s = Session::from_bytes(pkg).unwrap();
    let before = s.doc().clone();

    // 无图片/方程时幂等，不产生撤销记录
    assert_eq!(
        ok(&mut s, "edit.removeStickerImage", json!({"topic":"plain"}))["changed"],
        false
    );
    assert!(!s.can_undo() && !s.is_dirty());

    // 移除普通图片
    assert_eq!(
        ok(&mut s, "edit.removeStickerImage", json!({"topic":"r"}))["changed"],
        true
    );
    assert_eq!(field(&s, "r", "image"), None);
    assert_eq!(field(&s, "r", "unknown"), Some(json!({"k":1})));
    assert_eq!(
        ok(&mut s, "edit.removeStickerImage", json!({"topic":"r"}))["changed"],
        false
    );

    // 撤销恢复普通图片
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    assert!(!s.is_dirty());

    // 移除方程：同时清除 isMathJaxImage 与 org.xmind.ui.mathJax，但保留其他扩展
    assert_eq!(
        ok(&mut s, "edit.removeStickerImage", json!({"topic":"eq"}))["changed"],
        true
    );
    assert_eq!(field(&s, "eq", "image"), None);
    assert_eq!(
        field(&s, "eq", "extensions"),
        Some(json!([{"provider":"org.xmind.ui.keep","content":{"v":1}}]))
    );

    // 一步撤销同时恢复方程图片与 mathJax 扩展
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(field(&s, "eq", "image"), None);

    // 保存后包内共享资源仍完好
    let dir = TempDir::new("remove-sticker-image");
    let out = dir.path("out.xmind");
    ok(&mut s, "file.saveAs", json!({"path": out}));
    let saved = Session::open(PathBuf::from(out).as_path()).unwrap();
    assert_eq!(field(&saved, "eq", "image"), None);
    assert_eq!(
        saved
            .package()
            .entry_bytes("resources/data.bin")
            .unwrap()
            .unwrap(),
        b"\0\xff\n"
    );
}

#[test]
fn preview_missing_topic() {
    let pkg = resource_package(&json!([{"id":"s","rootTopic":{"id":"r"}}]).to_string());
    let mut s = Session::from_bytes(pkg).unwrap();
    // 主题无 image 字段
    let result = run(&mut s, "image.preview", json!({"topic": "r"}));
    assert!(result.is_err());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn preview_external_link_only() {
    let pkg = resource_package(
        &json!([{"id":"s","rootTopic":{"id":"r","image":{"src":"https://example.com/a.png"}}}])
            .to_string(),
    );
    let mut s = Session::from_bytes(pkg).unwrap();
    // 仅外链，包内无对应资源
    let result = run(&mut s, "image.preview", json!({"topic": "r"}));
    assert!(result.is_err());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn image_selection_skips_formula_and_does_not_fetch_links() {
    let mut s=Session::from_bytes(resource_package(&json!([{"id":"s","rootTopic":{"id":"r","image":{"src":"xap:resources/data.bin","isMathJaxImage":true},"children":{"attached":[{"id":"a","image":{"src":"https://example.org/a.png"}},{"id":"b","image":{"src":" "}}]}}}]).to_string())).unwrap();
    assert_eq!(
        ok(&mut s, "select.images", json!({}))["topics"],
        json!(["a"])
    );
    assert!(!s.can_undo());
}
