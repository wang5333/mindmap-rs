use super::*;

#[test]
fn new_from_template_and_library_build_structured_maps() {
    let mut s = Session::blank();

    let list = ok(&mut s, "file.newFromTemplate", json!({ "list": true }));
    assert!(list["templates"].as_array().unwrap().len() >= 9);

    let created = ok(
        &mut s,
        "file.newFromTemplate",
        json!({ "template": "project-plan", "title": "Q4 发布计划" }),
    );
    assert_eq!(created["template"], "project-plan");
    assert!(created["topics"].as_u64().unwrap() >= 8);
    assert_eq!(
        ok(&mut s, "doc.outline", json!({}))[0]["title"],
        "Q4 发布计划"
    );

    // 脏文档未传 discardChanges 时拒绝替换
    let r = root(&mut s, 0);
    add(&mut s, &r, "未保存改动");
    assert_eq!(
        run(
            &mut s,
            "file.newFromLibrary",
            json!({ "item": "decision-tree" })
        )
        .unwrap_err()
        .code(),
        "unsaved"
    );

    let lib_list = ok(&mut s, "file.newFromLibrary", json!({ "list": true }));
    assert!(lib_list["items"].as_array().unwrap().len() >= 5);

    let lib = ok(
        &mut s,
        "file.newFromLibrary",
        json!({ "item": "decision-tree", "discardChanges": true }),
    );
    assert_eq!(lib["item"], "decision-tree");
    assert!(lib["topics"].as_u64().unwrap() >= 8);
}

#[test]
fn save_location_file_cache_and_version_history_roundtrip() {
    let mut s = Session::blank();
    let loc = ok(
        &mut s,
        "file.saveLocation",
        json!({ "location": "cloud", "directory": "/tmp/mindmaps" }),
    );
    assert_eq!(loc["location"], "cloud");
    assert_eq!(loc["directory"], "/tmp/mindmaps");
    assert!(run(&mut s, "file.saveLocation", json!({ "location": "ftp" })).is_err());

    let r = root(&mut s, 0);
    add(&mut s, &r, "初版分支");
    let snap = ok(
        &mut s,
        "file.fileCache",
        json!({ "action": "snapshot", "title": "备份1" }),
    );
    let cache_id = snap["id"].as_str().unwrap().to_string();
    assert_eq!(
        ok(&mut s, "file.fileCache", json!({ "action": "list" }))["count"],
        1
    );

    let ver = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "create", "label": "里程碑 v1" }),
    );
    let ver_id = ver["id"].as_str().unwrap().to_string();

    add(&mut s, &r, "后续分支");
    assert_eq!(s.doc().live_count(), 3);

    // 恢复缓存
    let restored = ok(
        &mut s,
        "file.fileCache",
        json!({ "action": "restore", "id": cache_id, "discardChanges": true }),
    );
    assert_eq!(restored["topics"], 2);
    assert_eq!(
        ok(&mut s, "file.fileCache", json!({ "action": "clear" }))["cleared"],
        1
    );

    // 恢复版本历史
    let v_restored = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "restore", "version": ver_id, "discardChanges": true }),
    );
    assert_eq!(v_restored["topics"], 2);
    assert_eq!(
        ok(&mut s, "file.versionHistory", json!({ "action": "list" }))["count"],
        1
    );
}

#[test]
fn set_password_open_encrypted_undo_redo_and_readonly() {
    let dir = TempDir::new("encrypted");
    let path = dir.path("secret.xmind");

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "机密条目");

    let set = ok(
        &mut s,
        "file.setPassword",
        json!({ "password": "alpha-123", "hint": "希腊字母" }),
    );
    assert_eq!(set["protected"], true);
    assert_eq!(set["hint"], "希腊字母");

    // 撤销与重做密码设置
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().sheets()[0].extra.get("extensions").is_none());
    ok(&mut s, "edit.redo", json!({}));

    ok(&mut s, "file.saveAs", json!({ "path": path }));

    // 打开加密文件：先读提示、再输错密码、再输对密码
    let mut reader = Session::blank();
    let hint = ok(
        &mut reader,
        "file.openEncrypted",
        json!({ "path": path, "hintOnly": true }),
    );
    assert_eq!(hint["encrypted"], true);
    assert_eq!(hint["hint"], "希腊字母");

    assert!(
        run(
            &mut reader,
            "file.openEncrypted",
            json!({ "path": path, "password": "wrong" })
        )
        .is_err()
    );

    let opened = ok(
        &mut reader,
        "file.openEncrypted",
        json!({ "path": path, "password": "alpha-123" }),
    );
    assert_eq!(opened["unlocked"], true);
    assert_eq!(opened["topics"], 2);

    // 移除密码需校验旧密码
    assert!(run(&mut reader, "file.setPassword", json!({ "remove": true })).is_err());
    let removed = ok(
        &mut reader,
        "file.setPassword",
        json!({ "currentPassword": "alpha-123", "remove": true }),
    );
    assert_eq!(removed["protected"], false);

    // 只读文件拒绝 setPassword
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "file.setPassword", json!({ "password": "123" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

#[test]
fn encrypted_package_hides_plaintext_and_encrypts_attachments_until_unlocked() {
    let dir = TempDir::new("real-encryption-audit");
    let att_file = dir.path("secret-note.txt");
    let att_secret = b"TOP_SECRET_ATTACHMENT_PAYLOAD_999";
    std::fs::write(&att_file, att_secret).unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let secret_topic = add(&mut s, &r, "绝密财务报表2026");
    let att = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": secret_topic, "path": att_file }),
    );
    let att_entry = att["entry"].as_str().unwrap().to_string();

    ok(
        &mut s,
        "file.setPassword",
        json!({ "password": "Strong!Pass#2026", "hint": "年份口令" }),
    );
    let enc_path = dir.path("vault.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": enc_path }));

    // 1. 直接用普通方式打开：必须只读且无法读到任何正文大纲
    let mut plain_open = Session::open(PathBuf::from(&enc_path).as_path()).unwrap();
    assert!(plain_open.package().is_encrypted());
    assert!(!plain_open.is_readable());
    assert!(matches!(plain_open.access(), Access::ReadOnly(_)));
    assert_eq!(plain_open.doc().live_count(), 0);
    assert!(run(&mut plain_open, "doc.outline", json!({})).is_err());

    // 2. 直接读取 ZIP 内部 content.json 与附件条目：绝不能出现明文标题或附件明文
    let raw_content = plain_open
        .package()
        .entry_bytes("content.json")
        .unwrap()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&raw_content).contains("绝密财务报表2026"),
        "加密后的 content.json 不得包含明文标题"
    );
    let raw_att = plain_open
        .package()
        .entry_bytes(&att_entry)
        .unwrap()
        .unwrap();
    assert!(
        !raw_att.windows(att_secret.len()).any(|w| w == att_secret),
        "加密后的附件条目不得包含明文字节"
    );

    // 3. 验证 manifest.json 符合原版 encryption-data 与 password-hint 结构
    let manifest_raw = plain_open
        .package()
        .entry_bytes("manifest.json")
        .unwrap()
        .unwrap();
    let manifest: Value = serde_json::from_slice(&manifest_raw).unwrap();
    assert_eq!(manifest["password-hint"], "年份口令");
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["algorithm-name"],
        "AES/CBC/PKCS5Padding"
    );
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["key-derivation-name"],
        "PBKDF2WithHmacSHA512"
    );
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["size"],
        128
    );
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["iteration-count"],
        1024
    );

    // 4. 错误口令必须被拒绝，正确口令能完整解密正文和附件
    let mut reader = Session::blank();
    assert!(
        run(
            &mut reader,
            "file.openEncrypted",
            json!({ "path": enc_path, "password": "wrong-password" })
        )
        .is_err()
    );
    let unlocked = ok(
        &mut reader,
        "file.openEncrypted",
        json!({ "path": enc_path, "password": "Strong!Pass#2026" }),
    );
    assert_eq!(unlocked["encrypted"], true);
    assert_eq!(unlocked["unlocked"], true);
    assert_eq!(unlocked["topics"], 2);
    assert!(tree(&mut reader, 0).contains("绝密财务报表2026"));

    // 解密后的包内附件也可正常导出并逐字节一致
    let extracted_att = dir.path("decrypted-note.txt");
    ok(
        &mut reader,
        "export.saveAttachment",
        json!({ "topic": secret_topic, "path": extracted_att }),
    );
    assert_eq!(std::fs::read(&extracted_att).unwrap(), att_secret);

    // 5. 移除密码后再保存，恢复为明文可读包，且附件完好无损
    ok(
        &mut reader,
        "file.setPassword",
        json!({ "currentPassword": "Strong!Pass#2026", "remove": true }),
    );
    let plain_path = dir.path("unencrypted.xmind");
    ok(&mut reader, "file.saveAs", json!({ "path": plain_path }));
    let mut reopened_plain = Session::open(PathBuf::from(&plain_path).as_path()).unwrap();
    assert!(!reopened_plain.package().is_encrypted());
    assert!(reopened_plain.is_readable());
    assert!(tree(&mut reopened_plain, 0).contains("绝密财务报表2026"));
    assert_eq!(
        reopened_plain
            .package()
            .entry_bytes(&att_entry)
            .unwrap()
            .unwrap(),
        att_secret
    );
}

#[test]
fn close_file_repair_open_and_open_attachment() {
    let dir = TempDir::new("close-repair-attach");

    // file.closeFile 云端未同步警告与确认关闭
    let mut s = Session::blank();
    ok(&mut s, "file.saveLocation", json!({ "location": "cloud" }));
    let r = root(&mut s, 0);
    add(&mut s, &r, "未同步修改");
    let warn = ok(&mut s, "file.closeFile", json!({}));
    assert_eq!(warn["closed"], false);
    assert_eq!(warn["needsConfirmation"], true);
    assert_eq!(warn["unsyncedWarning"], true);
    let closed = ok(&mut s, "file.closeFile", json!({ "discardChanges": true }));
    assert_eq!(closed["closed"], true);
    assert!(!s.is_dirty());

    // file.repairOpen 修复损坏文件
    let broken_path = dir.path("broken.xmind");
    std::fs::write(
        &broken_path,
        r#"[{"id":"s1","rootTopic":{"id":"r1","title":"受损导图","children":{"attached":[{"id":"c1","title":"抢救分支"}]}}}]"#,
    )
    .unwrap();
    let repaired = ok(&mut s, "file.repairOpen", json!({ "path": broken_path }));
    assert_eq!(repaired["repaired"], true);
    assert!(repaired["recoveredTopics"].as_u64().unwrap() >= 2);

    // file.openAttachment 提取真实样本附件
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind");
    let mut att_session = Session::open(&sample).unwrap();
    let att_topic = att_session
        .doc()
        .walk(att_session.doc().sheets()[0].root)
        .find_map(|k| {
            let t = att_session.doc().topic(k)?;
            t.extra
                .get("href")
                .and_then(Value::as_str)
                .filter(|h| h.starts_with("xap:resources/"))
                .map(|_| t.id.clone())
        })
        .unwrap();
    let out_file = dir.path("extracted.bin");
    let opened = ok(
        &mut att_session,
        "file.openAttachment",
        json!({ "topic": att_topic, "path": out_file, "mode": "saveAndOpen" }),
    );
    assert_eq!(opened["openRequested"], true);
    assert!(opened["bytes"].as_u64().is_some());
    assert!(PathBuf::from(&out_file).exists());
}
