use super::*;

#[test]
fn share_invite_manage_access_realtime_follow_and_report() {
    let mut s = Session::blank();

    // 邀请协作者
    let inv1 = ok(
        &mut s,
        "share.invite",
        json!({"email": "alice@example.com", "role": "editor", "message": "一起编辑"}),
    );
    assert_eq!(inv1["role"], "editor");
    assert_eq!(inv1["collaboratorCount"], 1);

    let inv2 = ok(
        &mut s,
        "share.invite",
        json!({"email": "bob@example.com", "role": "viewer"}),
    );
    assert_eq!(inv2["collaboratorCount"], 2);

    // 重复邀请更新角色
    let inv_upd = ok(
        &mut s,
        "share.invite",
        json!({"email": "bob@example.com", "role": "editor"}),
    );
    assert_eq!(inv_upd["updated"], true);
    assert_eq!(inv_upd["collaboratorCount"], 2);

    // 非法邮箱与角色拒绝
    assert!(matches!(
        run(&mut s, "share.invite", json!({"email": "bad-email"})),
        Err(CommandError::BadArgs(_))
    ));
    assert!(matches!(
        run(
            &mut s,
            "share.invite",
            json!({"email": "c@example.com", "role": "admin"})
        ),
        Err(CommandError::BadArgs(_))
    ));

    // 管理访问权限
    let set_owner = ok(
        &mut s,
        "share.manageAccess",
        json!({"action": "setRole", "email": "alice@example.com", "role": "owner"}),
    );
    assert_eq!(set_owner["role"], "owner");

    // 不能移除唯一所有者
    assert!(matches!(
        run(
            &mut s,
            "share.manageAccess",
            json!({"action": "remove", "email": "alice@example.com"})
        ),
        Err(CommandError::BadArgs(_))
    ));

    // 转让所有权并移除旧所有者
    let xfer = ok(
        &mut s,
        "share.manageAccess",
        json!({"action": "transferOwner", "email": "bob@example.com"}),
    );
    assert_eq!(xfer["owner"], "bob@example.com");

    // 实时协作
    let rt = ok(
        &mut s,
        "share.realtime",
        json!({"enabled": true, "showCursors": true}),
    );
    assert_eq!(rt["enabled"], true);
    assert_eq!(rt["onlineCount"], 3);

    // 跟随协作者视角
    let fv = ok(
        &mut s,
        "share.followView",
        json!({"collaborator": "bob@example.com"}),
    );
    assert_eq!(fv["following"], true);
    assert_eq!(fv["collaborator"], "bob@example.com");

    assert!(matches!(
        run(
            &mut s,
            "share.followView",
            json!({"collaborator": "nobody@example.com"})
        ),
        Err(CommandError::BadArgs(_))
    ));

    let fv_off = ok(&mut s, "share.followView", json!({"enabled": false}));
    assert_eq!(fv_off["following"], false);

    // 移除协作者
    let rem = ok(
        &mut s,
        "share.manageAccess",
        json!({"action": "remove", "email": "alice@example.com"}),
    );
    assert_eq!(rem["removed"], true);
    assert_eq!(rem["count"], 1);

    // 举报云端内容
    let rpt = ok(
        &mut s,
        "share.report",
        json!({"reason": "spam", "detail": "广告链接", "targetId": "cloud-1"}),
    );
    assert_eq!(rpt["status"], "submitted");
    assert_eq!(rpt["totalReports"], 1);
}

#[test]
fn cloud_save_upload_my_works_starred_and_trash() {
    let mut s = Session::blank();

    // 保存到我的导图
    let saved = ok(
        &mut s,
        "cloud.saveToCloud",
        json!({"space": "myWorks", "folder": "/项目", "title": "产品规划"}),
    );
    let f1 = saved["fileId"].as_str().unwrap().to_string();
    assert_eq!(saved["space"], "myWorks");
    assert_eq!(saved["revision"], 1);

    // 同名保存递增修订号且复用 fileId
    let saved2 = ok(
        &mut s,
        "cloud.saveToCloud",
        json!({"space": "myWorks", "folder": "/项目", "title": "产品规划"}),
    );
    assert_eq!(saved2["fileId"], f1);
    assert_eq!(saved2["revision"], 2);

    // 团队空间缺少 teamId 拒绝
    assert!(matches!(
        run(&mut s, "cloud.saveToCloud", json!({"space": "team"})),
        Err(CommandError::BadArgs(_))
    ));

    // 上传本地文件到团队
    let dir = TempDir::new("cloud-upload");
    let local_file = dir.path("arch.xmind");
    std::fs::write(&local_file, b"mock-xmind-bytes").unwrap();
    let up = ok(
        &mut s,
        "cloud.uploadLocal",
        json!({
            "teamId": "team-alpha",
            "path": local_file,
            "title": "架构设计",
            "folder": "/技术"
        }),
    );
    let f2 = up["fileId"].as_str().unwrap().to_string();
    assert_eq!(up["uploaded"], true);
    assert_eq!(up["byteSize"], 16);

    // 我的导图：新建文件夹、搜索、排序
    let fld = ok(
        &mut s,
        "cloud.myWorks",
        json!({"action": "createFolder", "folder": "归档"}),
    );
    assert!(fld["folders"].as_array().unwrap().contains(&json!("/归档")));

    let search = ok(
        &mut s,
        "cloud.myWorks",
        json!({"action": "search", "query": "架构", "sort": "name"}),
    );
    assert_eq!(search["count"], 1);
    assert_eq!(search["files"][0]["id"], f2);

    // 收藏与取消收藏
    let st = ok(&mut s, "cloud.starred", json!({"fileId": f1}));
    assert_eq!(st["starred"], true);
    let st_list = ok(&mut s, "cloud.starred", json!({"action": "list"}));
    assert_eq!(st_list["count"], 1);
    let st_off = ok(
        &mut s,
        "cloud.starred",
        json!({"action": "remove", "fileId": f1}),
    );
    assert_eq!(st_off["starred"], false);

    // 回收站：移入、列表、还原、移入、清空
    ok(
        &mut s,
        "cloud.trash",
        json!({"action": "move", "fileId": f1}),
    );
    let trash_list = ok(&mut s, "cloud.trash", json!({"action": "list"}));
    assert_eq!(trash_list["count"], 1);
    ok(
        &mut s,
        "cloud.trash",
        json!({"action": "restore", "fileId": f1}),
    );
    assert_eq!(
        ok(&mut s, "cloud.trash", json!({"action": "list"}))["count"],
        0
    );

    ok(
        &mut s,
        "cloud.trash",
        json!({"action": "move", "fileId": f2}),
    );
    let emptied = ok(&mut s, "cloud.trash", json!({"action": "empty"}));
    assert_eq!(emptied["removedCount"], 1);
}

#[test]
fn cloud_persistence_roundtrip_multi_sheet_trash_and_http_sync_verified() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let store_dir = TempDir::new("cloud-store-p0");
    let work_dir = TempDir::new("cloud-work-p0");
    let store_str = store_dir.0.display().to_string();

    // 1) 构造 4 张画布 + 真实内嵌附件，真实保存到云端持久化仓库
    let mut a = Session::blank_seeded(301);
    let r0 = root(&mut a, 0);
    ok(
        &mut a,
        "topic.setTitle",
        json!({ "topic": r0, "title": "总架构画布" }),
    );
    let child = add(&mut a, &r0, "核心模块");
    let att_src = work_dir.path("spec.txt");
    let att_bytes = b"real-attachment-payload-2026";
    std::fs::write(&att_src, att_bytes).unwrap();
    ok(
        &mut a,
        "insert.attachment",
        json!({ "topic": child, "path": att_src }),
    );
    for idx in 2..=4 {
        ok(
            &mut a,
            "sheet.add",
            json!({ "title": format!("画布{idx}") }),
        );
    }
    assert_eq!(a.doc().sheets().len(), 4);

    let saved = ok(
        &mut a,
        "cloud.saveToCloud",
        json!({ "title": "跨机完整包", "storeDir": store_str }),
    );
    assert_eq!(saved["verified"], true);
    assert_eq!(saved["synced"], true);
    let f_main = saved["fileId"].as_str().unwrap().to_string();
    let main_sha = saved["sha256"].as_str().unwrap().to_string();
    assert_eq!(main_sha.len(), 64);

    // 2) 多画布拆分上传（4 张画布按 3 拆分为 2 个真实 .xmind 包）
    let multi = ok(
        &mut a,
        "cloud.multiSheetUpload",
        json!({ "mode": "split", "chunkSize": 3, "title": "拆分导图", "storeDir": store_str }),
    );
    assert_eq!(multi["uploadedCount"], 2);
    assert_eq!(multi["verified"], true);
    let split_ids: Vec<String> = multi["uploadedFileIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();

    // 3) 上传本地文件并校验逐字节一致
    let local_bin = work_dir.path("raw-team-doc.bin");
    let local_payload = b"binary-team-payload-0123456789abcdef";
    std::fs::write(&local_bin, local_payload).unwrap();
    let uploaded = ok(
        &mut a,
        "cloud.uploadLocal",
        json!({
            "teamId": "team-core",
            "path": local_bin,
            "title": "二进制附件包",
            "storeDir": store_str
        }),
    );
    assert_eq!(uploaded["verified"], true);
    let f_local = uploaded["fileId"].as_str().unwrap().to_string();

    // 4) 全新独立 Session B 连接同一持久化目录（模拟异机/重启）验证全部真实字节
    let mut b = Session::blank_seeded(302);
    let list = ok(
        &mut b,
        "cloud.myWorks",
        json!({ "action": "list", "storeDir": store_str }),
    );
    assert_eq!(list["count"], 4);

    let dl_main = work_dir.path("downloaded-main.xmind");
    let dl_res = ok(
        &mut b,
        "cloud.myWorks",
        json!({ "action": "download", "fileId": f_main, "path": dl_main, "storeDir": store_str }),
    );
    assert_eq!(dl_res["verified"], true);
    let mut reopened = Session::open(std::path::Path::new(&dl_main)).unwrap();
    assert_eq!(reopened.doc().sheets().len(), 4);
    let extracted_att = work_dir.path("restored-spec.txt");
    ok(
        &mut reopened,
        "export.saveAttachment",
        json!({ "topic": child, "path": extracted_att, "overwrite": true }),
    );
    assert_eq!(std::fs::read(&extracted_att).unwrap(), att_bytes);

    // 验证多画布拆分的两个包分别真有 3 张和 1 张画布
    let dl_p1 = work_dir.path("split-1.xmind");
    let dl_p2 = work_dir.path("split-2.xmind");
    ok(
        &mut b,
        "cloud.myWorks",
        json!({ "action": "download", "fileId": split_ids[0], "path": dl_p1, "storeDir": store_str }),
    );
    ok(
        &mut b,
        "cloud.myWorks",
        json!({ "action": "download", "fileId": split_ids[1], "path": dl_p2, "storeDir": store_str }),
    );
    assert_eq!(
        Session::open(std::path::Path::new(&dl_p1))
            .unwrap()
            .doc()
            .sheets()
            .len(),
        3
    );
    assert_eq!(
        Session::open(std::path::Path::new(&dl_p2))
            .unwrap()
            .doc()
            .sheets()
            .len(),
        1
    );

    // 验证 uploadLocal 下载后逐字节等于原文件
    let dl_local = work_dir.path("downloaded-local.bin");
    ok(
        &mut b,
        "cloud.myWorks",
        json!({ "action": "download", "fileId": f_local, "path": dl_local, "storeDir": store_str }),
    );
    assert_eq!(std::fs::read(&dl_local).unwrap(), local_payload);

    // 5) 回收站持久化 + 损坏检测 + 还原校验 + 清空垃圾回收 blob
    ok(
        &mut b,
        "cloud.trash",
        json!({ "action": "move", "fileId": f_local, "storeDir": store_str }),
    );
    let local_sha = uploaded["sha256"].as_str().unwrap().to_string();
    let blob_path = store_dir.0.join("blobs").join(format!("{local_sha}.bin"));
    let backup_blob = std::fs::read(&blob_path).unwrap();
    // 故意篡改 blob，还原必须报错
    std::fs::write(&blob_path, b"corrupted-bytes").unwrap();
    assert!(
        run(
            &mut b,
            "cloud.trash",
            json!({ "action": "restore", "fileId": f_local, "storeDir": store_str })
        )
        .is_err()
    );
    // 恢复完好 blob 后允许还原
    std::fs::write(&blob_path, &backup_blob).unwrap();
    let restored = ok(
        &mut b,
        "cloud.trash",
        json!({ "action": "restore", "fileId": f_local, "storeDir": store_str }),
    );
    assert_eq!(restored["verified"], true);
    // 移入回收站并清空后，孤儿 blob 被物理回收
    ok(
        &mut b,
        "cloud.trash",
        json!({ "action": "move", "fileId": f_local, "storeDir": store_str }),
    );
    let emptied = ok(
        &mut b,
        "cloud.trash",
        json!({ "action": "empty", "storeDir": store_str }),
    );
    assert_eq!(emptied["removedCount"], 1);
    assert!(!blob_path.exists());

    // 6) 离线队列 + 真实回环 HTTP 云端同步服务冲刷校验 + 不可达端点真实失败
    ok(
        &mut b,
        "cloud.syncStatus",
        json!({ "action": "offline", "storeDir": store_str }),
    );
    let queued = ok(
        &mut b,
        "cloud.saveToCloud",
        json!({ "title": "离线编辑包", "storeDir": store_str }),
    );
    assert_eq!(queued["synced"], false);
    assert_eq!(queued["queued"], true);
    assert_eq!(queued["pendingCount"], 1);
    let expected_sha = queued["sha256"].as_str().unwrap().to_string();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let expected_for_srv = expected_sha.clone();
    let server = std::thread::spawn(move || {
        // 响应 3 次请求：configure /health、reconnect /health、reconnect /files/upload（以及 flush 内部 /health）
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut req_buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(300)));
            while let Ok(n) = stream.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                req_buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = req_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&req_buf[..pos]);
                    let content_len = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if req_buf.len() >= pos + 4 + content_len {
                        break;
                    }
                }
            }
            let req_text = String::from_utf8_lossy(&req_buf);
            let first_line = req_text.lines().next().unwrap_or("");
            let body = if first_line.contains("/files/upload") {
                let body_part = req_text.split("\r\n\r\n").nth(1).unwrap_or("{}");
                let parsed: Value = serde_json::from_str(body_part).unwrap_or(Value::Null);
                assert_eq!(parsed["sha256"].as_str(), Some(expected_for_srv.as_str()));
                json!({ "ok": true, "sha256": expected_for_srv })
            } else {
                json!({ "ok": true, "service": "self-hosted-cloud" })
            };
            let body_bytes = serde_json::to_vec(&body).unwrap();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body_bytes.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(&body_bytes);
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });

    let ep = format!("http://{addr}");
    let cfg = ok(
        &mut b,
        "cloud.syncStatus",
        json!({ "action": "configure", "endpoint": ep, "storeDir": store_str }),
    );
    assert_eq!(cfg["backend"], "http");
    let synced = ok(
        &mut b,
        "cloud.syncStatus",
        json!({ "action": "reconnect", "storeDir": store_str }),
    );
    assert_eq!(synced["online"], true);
    assert_eq!(synced["flushedCount"], 1);
    assert_eq!(synced["pendingQueueCount"], 0);
    let _ = server.join();

    // 服务端退出后再次重连必须报错，绝不假装在线
    assert!(
        run(
            &mut b,
            "cloud.syncStatus",
            json!({ "action": "reconnect", "storeDir": store_str })
        )
        .is_err()
    );
}
