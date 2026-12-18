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
fn file_cache_persists_to_disk_and_recovers_after_crash_restart() {
    let dir = TempDir::new("crash-recovery-cache");
    let cache_dir = dir.path("autosave");

    // 1. 模拟编辑中触发持久化自动备份，随后进程崩溃（丢弃原会话）
    let snap_id = {
        let mut s = Session::blank();
        let skipped = ok(
            &mut s,
            "file.fileCache",
            json!({ "action": "autoBackup", "cacheDir": cache_dir }),
        );
        assert_eq!(skipped["skipped"], true);

        let r = root(&mut s, 0);
        let p = add(&mut s, &r, "崩溃前未保存节点");
        add(&mut s, &p, "重要子节点");
        let snap = ok(
            &mut s,
            "file.fileCache",
            json!({ "action": "autoBackup", "cacheDir": cache_dir, "title": "崩溃前快照" }),
        );
        assert_eq!(snap["persisted"], true);
        assert!(PathBuf::from(snap["file"].as_str().unwrap()).is_file());
        snap["id"].as_str().unwrap().to_string()
    };

    // 2. 全新空会话重启后，能列出磁盘持久化快照并完整恢复树结构
    let mut fresh = Session::blank();
    let listed = ok(
        &mut fresh,
        "file.fileCache",
        json!({ "action": "list", "cacheDir": cache_dir }),
    );
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["items"][0]["id"], snap_id);
    assert_eq!(listed["items"][0]["persisted"], true);

    let restored = ok(
        &mut fresh,
        "file.fileCache",
        json!({ "action": "restore", "id": snap_id, "cacheDir": cache_dir }),
    );
    assert_eq!(restored["restoredFromDisk"], true);
    assert_eq!(restored["topics"], 3);
    let outline = tree(&mut fresh, 0);
    assert!(outline.contains("崩溃前未保存节点"));
    assert!(outline.contains("  重要子节点"));

    // 3. 清空后磁盘快照同步清理
    let cleared = ok(
        &mut fresh,
        "file.fileCache",
        json!({ "action": "clear", "cacheDir": cache_dir }),
    );
    assert_eq!(cleared["cleared"], 1);
    assert_eq!(
        ok(
            &mut fresh,
            "file.fileCache",
            json!({ "action": "list", "cacheDir": cache_dir })
        )["count"],
        0
    );
}

#[test]
fn repair_open_recovers_hierarchy_resources_and_reports_losses() {
    let dir = TempDir::new("repair-damaged-xmind");
    let img_bytes = {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 180, 90, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };

    // 构造含重复 ID、缺失资源断链、断链关系线但带完好层级与完好图片的受损 .xmind 包
    let damaged_content = json!([
        {
            "id": "s1",
            "title": "受损主画布",
            "rootTopic": {
                "id": "r1",
                "title": "项目根",
                "children": {
                    "attached": [
                        {
                            "id": "dup-id",
                            "title": "一级节点",
                            "notes": { "plain": { "content": "重要说明" } },
                            "image": { "src": "xap:resources/good.png", "width": 4, "height": 4 },
                            "children": {
                                "attached": [
                                    {
                                        "id": "dup-id",
                                        "title": "二级子节点（重复ID）",
                                        "href": "xap:resources/missing-file.pdf"
                                    }
                                ]
                            }
                        }
                    ]
                }
            },
            "relationships": [
                { "id": "rel-bad", "end1Id": "r1", "end2Id": "non-existent" }
            ]
        },
        {
            "id": "s-broken",
            "title": "无根画布"
        }
    ])
    .to_string();

    let pkg = stored_zip(&[
        ("content.json", damaged_content.as_bytes()),
        ("metadata.json", b"{}"),
        ("resources/good.png", &img_bytes),
    ]);
    let damaged_path = dir.path("damaged.xmind");
    std::fs::write(&damaged_path, &pkg).unwrap();

    // 普通打开因重复 ID 只能只读
    let normal = Session::open(PathBuf::from(&damaged_path).as_path()).unwrap();
    assert!(matches!(normal.access(), Access::ReadOnly(_)));

    // file.repairOpen 结构化修复：恢复层级、笔记、真实图片资源，并详报修复动作与损失清单
    let mut s = Session::blank();
    let res = ok(&mut s, "file.repairOpen", json!({ "path": damaged_path }));
    assert_eq!(res["repaired"], true);
    assert_eq!(res["recoveredSheets"], 1);
    assert_eq!(res["recoveredTopics"], 3);
    assert_eq!(res["recoveredResources"], 1);
    assert!(matches!(s.access(), Access::Editable));

    let outline = tree(&mut s, 0);
    assert!(outline.contains("项目根"));
    assert!(outline.contains("  一级节点"));
    assert!(outline.contains("    二级子节点（重复ID）"));

    let actions = res["repairActions"].as_array().unwrap();
    assert!(
        actions
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("重复主题 ID")),
        "应记录重复 ID 修复动作：{actions:?}"
    );
    let losses = res["losses"].as_array().unwrap();
    assert!(
        losses
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("missing-file.pdf")),
        "应报告丢失附件引用：{losses:?}"
    );
    assert!(
        losses
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("rel-bad")),
        "应报告丢弃断链关系线：{losses:?}"
    );
    assert!(
        losses
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("rootTopic")),
        "应报告丢弃缺失 rootTopic 的画布：{losses:?}"
    );

    // 验证完好图片资源已真实恢复进包，可逐字节导出
    let node_id = id(&mut s, "一级节点");
    let out_img = dir.path("recovered.png");
    ok(
        &mut s,
        "export.saveTopicImage",
        json!({ "topic": node_id, "path": out_img }),
    );
    assert_eq!(std::fs::read(&out_img).unwrap(), img_bytes);
}

#[test]
fn security_prompt_enforced_before_opening_external_links_and_attachments() {
    let dir = TempDir::new("security-enforcement");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t_web = add(&mut s, &r, "外网");
    let t_sh = add(&mut s, &r, "危险脚本");
    let t_att = add(&mut s, &r, "危险附件");

    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": t_web, "url": "https://untrusted.example/page" }),
    );
    ok(
        &mut s,
        "insert.fileLink",
        json!({ "topic": t_sh, "path": "/tmp/install.sh" }),
    );

    let script_src = dir.path("run.sh");
    std::fs::write(&script_src, b"#!/bin/sh\necho hi\n").unwrap();
    ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t_att, "path": script_src }),
    );

    // 1. 未信任外链：link.open 必须提示 blockedBySecurity / requiresPrompt，confirmed=true 后放行
    let web_blocked = ok(&mut s, "link.open", json!({ "topic": t_web }));
    assert_eq!(web_blocked["opened"], false);
    assert_eq!(web_blocked["blockedBySecurity"], true);
    assert_eq!(web_blocked["requiresPrompt"], true);
    let web_ok = ok(
        &mut s,
        "link.open",
        json!({ "topic": t_web, "confirmed": true, "trust": true }),
    );
    assert_eq!(web_ok["opened"], true);
    assert_eq!(web_ok["blockedBySecurity"], false);
    // 加入白名单后无需再次确认
    let web_trusted = ok(&mut s, "link.open", json!({ "topic": t_web }));
    assert_eq!(web_trusted["opened"], true);

    // 2. 高危脚本链接：未确认时硬拦截报错，confirmed=true 后放行
    assert!(run(&mut s, "link.open", json!({ "topic": t_sh })).is_err());
    let sh_ok = ok(
        &mut s,
        "link.open",
        json!({ "topic": t_sh, "confirmed": true }),
    );
    assert_eq!(sh_ok["opened"], true);

    // 3. 高危可执行附件：saveAndOpen 未确认硬拦截且不落盘，saveOnly 或 confirmed=true 允许
    let out_sh = dir.path("extracted.sh");
    assert!(
        run(
            &mut s,
            "file.openAttachment",
            json!({ "topic": t_att, "path": out_sh, "mode": "saveAndOpen" })
        )
        .is_err()
    );
    assert!(!PathBuf::from(&out_sh).exists());
    let saved_only = ok(
        &mut s,
        "file.openAttachment",
        json!({ "topic": t_att, "path": out_sh, "mode": "saveOnly" }),
    );
    assert_eq!(saved_only["openAllowed"], false);
    assert!(PathBuf::from(&out_sh).is_file());
    let opened_confirmed = ok(
        &mut s,
        "file.openAttachment",
        json!({ "topic": t_att, "path": out_sh, "mode": "saveAndOpen", "overwrite": true, "confirmed": true }),
    );
    assert_eq!(opened_confirmed["openAllowed"], true);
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

#[test]
fn save_location_version_history_and_close_file_sync_queue_protection() {
    let local_dir = TempDir::new("save-loc-local");
    let cloud_dir = TempDir::new("save-loc-cloud");
    let local_str = local_dir.0.display().to_string();
    let cloud_str = cloud_dir.0.display().to_string();

    // 1) file.saveLocation(local + directory) 让无路径文档直接 file.save 真实落盘
    let mut s = Session::blank_seeded(401);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "项目计划" }),
    );
    add(&mut s, &r, "里程碑一");
    let loc_local = ok(
        &mut s,
        "file.saveLocation",
        json!({ "location": "local", "directory": local_str }),
    );
    assert_eq!(loc_local["location"], "local");
    let saved_local = ok(&mut s, "file.save", json!({}));
    assert_eq!(saved_local["location"], "local");
    let saved_path = PathBuf::from(saved_local["path"].as_str().unwrap());
    assert!(saved_path.exists());
    assert!(saved_path.starts_with(&local_dir.0));
    assert_eq!(Session::open(&saved_path).unwrap().doc().live_count(), 2);

    // 2) file.saveLocation(cloud + storeDir) 让 file.save 真实上传云端并可跨会话打开
    let loc_cloud = ok(
        &mut s,
        "file.saveLocation",
        json!({ "location": "cloud", "storeDir": cloud_str }),
    );
    assert_eq!(loc_cloud["cloudAvailable"], true);
    add(&mut s, &r, "云端新增分支");
    let saved_cloud = ok(&mut s, "file.save", json!({}));
    assert_eq!(saved_cloud["location"], "cloud");
    assert_eq!(saved_cloud["verified"], true);
    assert!(!s.is_dirty());
    let cloud_file_id = saved_cloud["fileId"].as_str().unwrap().to_string();

    let mut peer = Session::blank_seeded(402);
    let opened_peer = ok(
        &mut peer,
        "cloud.myWorks",
        json!({ "action": "open", "fileId": cloud_file_id, "storeDir": cloud_str }),
    );
    assert_eq!(opened_peer["topics"], 3);

    // 3) file.versionHistory 跨全新会话持久化列出与恢复
    let v1 = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "create", "label": "审定版 v1", "docKey": "plan-doc", "storeDir": cloud_str }),
    );
    assert_eq!(v1["persisted"], true);
    add(&mut s, &r, "后续临时改动");
    let _v2 = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "create", "label": "草稿 v2", "docKey": "plan-doc", "storeDir": cloud_str }),
    );

    let mut restarted = Session::blank_seeded(403);
    let hist = ok(
        &mut restarted,
        "file.versionHistory",
        json!({ "action": "list", "docKey": "plan-doc", "storeDir": cloud_str }),
    );
    assert_eq!(hist["count"], 2);
    let restored = ok(
        &mut restarted,
        "file.versionHistory",
        json!({
            "action": "restore",
            "version": v1["id"].as_str().unwrap(),
            "docKey": "plan-doc",
            "storeDir": cloud_str,
            "discardChanges": true
        }),
    );
    assert_eq!(restored["verified"], true);
    assert_eq!(restored["topics"], 3);

    // 4) file.closeFile 真实依据待同步队列发出警告并保护未传内容不丢失
    ok(
        &mut s,
        "cloud.syncStatus",
        json!({ "action": "offline", "storeDir": cloud_str }),
    );
    add(&mut s, &r, "离线未传分支");
    let offline_save = ok(&mut s, "file.save", json!({}));
    assert_eq!(offline_save["queued"], true);
    assert!(!s.is_dirty());

    // 虽然本地已清理脏标志，但待同步队列非空，closeFile 必须拦截警告
    let blocked_close = ok(&mut s, "file.closeFile", json!({}));
    assert_eq!(blocked_close["closed"], false);
    assert_eq!(blocked_close["needsConfirmation"], true);
    assert_eq!(blocked_close["unsyncedWarning"], true);
    assert_eq!(blocked_close["pendingSyncCount"], 1);

    // 确认关闭后，磁盘待同步队列仍被完整保留，重连即可冲刷上传
    let forced_close = ok(&mut s, "file.closeFile", json!({ "discardChanges": true }));
    assert_eq!(forced_close["closed"], true);
    assert_eq!(forced_close["pendingQueuePreserved"], true);
    let status_after = ok(
        &mut restarted,
        "cloud.syncStatus",
        json!({ "action": "reconnect", "storeDir": cloud_str }),
    );
    assert_eq!(status_after["flushedCount"], 1);
    assert_eq!(status_after["pendingQueueCount"], 0);
}
