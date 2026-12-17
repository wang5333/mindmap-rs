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
