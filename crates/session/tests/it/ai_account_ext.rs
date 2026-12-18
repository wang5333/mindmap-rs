use super::*;

#[test]
fn ai_illustration_and_remove_background_with_undo_redo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let ill = ok(
        &mut s,
        "ai.illustration",
        json!({ "topic": r, "style": "3d", "prompt": "火箭发射", "width": 320, "height": 240 }),
    );
    assert_eq!(ill["style"], "3d");
    assert_eq!(field(&s, &r, "image").unwrap()["aiGenerated"], true);

    let rm = ok(&mut s, "ai.removeImageBackground", json!({ "topic": r }));
    assert_eq!(rm["backgroundRemoved"], true);
    assert_eq!(field(&s, &r, "image").unwrap()["backgroundRemoved"], true);

    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &r, "image")
            .unwrap()
            .get("backgroundRemoved")
            .is_none()
    );

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(field(&s, &r, "image").unwrap()["backgroundRemoved"], true);

    assert!(
        run(
            &mut s,
            "ai.illustration",
            json!({ "topic": r, "style": "invalid" })
        )
        .is_err()
    );

    let c = add(&mut s, &r, "无图节点");
    assert!(run(&mut s, "ai.removeImageBackground", json!({ "topic": c })).is_err());
}

#[test]
fn ai_credits_map_refine_and_reorganize() {
    let mut s = Session::blank();
    // 审计依据：原版点数体系不适用于开放模型——本地余额不得自行增加；
    // 未配置用量查询端点时如实报告未知，purchase/consume 一律明确拒绝。
    let st = ok(&mut s, "ai.credits", json!({}));
    assert!(st["balance"].is_null(), "不得虚构本地余额");
    assert_eq!(st["usageConfigured"], false);
    assert!(
        run(
            &mut s,
            "ai.credits",
            json!({ "action": "purchase", "amount": 500 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "ai.credits",
            json!({ "action": "consume", "amount": 50 })
        )
        .is_err()
    );

    let r = root(&mut s, 0);
    add(&mut s, &r, "  Gamma   Topic  ");
    add(&mut s, &r, "Alpha");
    add(&mut s, &r, "Beta");

    let ref_res = ok(&mut s, "ai.mapRefine", json!({ "strategy": "whitespace" }));
    assert_eq!(ref_res["refinedCount"], 1);

    let reorg = ok(
        &mut s,
        "ai.reorganize",
        json!({ "topic": r, "strategy": "alphabetical" }),
    );
    assert_eq!(reorg["childCount"], 3);
    let outline = ok(&mut s, "doc.outline", json!({}));
    assert_eq!(outline[1]["title"], "Alpha");
    assert_eq!(outline[2]["title"], "Beta");
    assert_eq!(outline[3]["title"], "Gamma Topic");

    ok(&mut s, "edit.undo", json!({}));
    let outline_after_undo = ok(&mut s, "doc.outline", json!({}));
    assert_eq!(outline_after_undo[1]["title"], "Gamma Topic");
}

#[test]
fn ai_thinking_mcp_cli_and_account_signin_signout() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = ok(
        &mut s,
        "ai.thinking",
        json!({ "action": "toggle", "enabled": true }),
    );
    assert_eq!(t1["open"], true);
    let t2 = ok(
        &mut s,
        "ai.thinking",
        json!({ "action": "addToNote", "topic": r, "content": "思考链路记录" }),
    );
    assert_eq!(t2["addedToNote"], true);
    assert!(field(&s, &r, "notes").is_some());
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &r, "notes").is_none());

    let mcp = ok(
        &mut s,
        "ai.mcp",
        json!({ "enabled": true, "transport": "sse", "port": 39000 }),
    );
    assert_eq!(mcp["enabled"], true);
    assert_eq!(mcp["transport"], "sse");
    assert!(run(&mut s, "ai.mcp", json!({ "port": 80 })).is_err());

    // 审计依据：安装动作只改布尔值是模拟；真实安装需要来源文件并真实复制验证。
    assert!(run(&mut s, "ai.cli", json!({ "action": "install" })).is_err());
    let dir = TempDir::new("legacy-cli");
    let fake = dir.path("mm-src");
    std::fs::write(&fake, "#!/bin/sh\necho 'mm mindmap tool'\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let cli = ok(
        &mut s,
        "ai.cli",
        json!({ "action": "install", "binaryPath": fake, "targetDir": dir.path("bin") }),
    );
    assert_eq!(cli["installed"], true);
    assert_eq!(cli["verified"], true);
    let cli_off = ok(&mut s, "ai.cli", json!({ "action": "uninstall" }));
    assert_eq!(cli_off["installed"], false);

    let signed_in = ok(
        &mut s,
        "account.signIn",
        json!({ "method": "email", "email": "user@example.com", "name": "测试用户" }),
    );
    assert_eq!(signed_in["signedIn"], true);
    assert_eq!(signed_in["name"], "测试用户");

    let signed_out = ok(&mut s, "account.signOut", json!({}));
    assert_eq!(signed_out["signedIn"], false);
    assert_eq!(signed_out["wasSignedIn"], true);

    assert!(
        run(
            &mut s,
            "account.signIn",
            json!({ "method": "email", "email": "bad-email" })
        )
        .is_err()
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for (cmd, args) in [
        ("ai.illustration", json!({ "topic": "x" })),
        ("ai.mapRefine", json!({})),
        ("ai.reorganize", json!({})),
        ("ai.removeImageBackground", json!({ "topic": "x" })),
        ("ai.thinking", json!({})),
    ] {
        assert_eq!(
            run(&mut ro, cmd, args).unwrap_err().code(),
            "read-only",
            "{cmd}"
        );
    }
}

#[test]
fn open_ai_provider_real_http_text_image_bg_removal_and_failure_guards() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    // 构造一张真实 24x24 白底中心 10x10 红色方块的 PNG
    let sample_png = {
        let mut img = image::RgbaImage::from_pixel(24, 24, image::Rgba([255, 255, 255, 255]));
        for y in 7..17 {
            for x in 7..17 {
                img.put_pixel(x, y, image::Rgba([210, 40, 40, 255]));
            }
        }
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };
    let sample_png_b64 = mm_export::base64(&sample_png);

    // 起一个真实本地回环 HTTP 服务端，模拟任意自选 OpenAI 兼容模型（文本 + 图像）
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let b64_for_server = sample_png_b64.clone();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let body = if first_line.contains("/images/generations") {
                json!({
                    "data": [{ "b64_json": b64_for_server }],
                    "usage": { "images": 1 }
                })
                .to_string()
            } else {
                json!({
                    "choices": [{
                        "message": { "content": r#"["真实模型分支A","真实模型分支B","真实模型分支C"]"# }
                    }],
                    "usage": { "prompt_tokens": 12, "completion_tokens": 18 }
                })
                .to_string()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });

    let dir = TempDir::new("open-ai-real-e2e");
    let mut s = Session::blank();

    // 1. 禁止明文传入 apiKey
    assert!(
        run(
            &mut s,
            "ai.provider",
            json!({
                "action": "configure",
                "protocol": "openai-compat",
                "endpoint": format!("http://{addr}/v1"),
                "model": "local-qwen",
                "apiKey": "sk-must-reject"
            })
        )
        .is_err()
    );

    // 2. 配置自选 OpenAI 兼容本地端点
    let cfg = ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "openai-compat",
            "endpoint": format!("http://{addr}/v1"),
            "model": "local-qwen",
            "imageModel": "local-flux",
            "timeoutMs": 5000
        }),
    );
    assert_eq!(cfg["configured"], true);
    assert_eq!(cfg["capabilities"]["text"], true);
    assert_eq!(cfg["capabilities"]["imageGenerate"], true);

    // 3. 真实调用文本模型生成导图分支
    let created = ok(
        &mut s,
        "ai.createWithAI",
        json!({ "source": "text", "prompt": "开源规划", "title": "模型生成导图" }),
    );
    assert_eq!(created["modelUsed"], true);
    assert_eq!(created["branchCount"], 3);
    assert_eq!(created["provider"]["model"], "local-qwen");
    let outline = tree(&mut s, 1);
    assert!(outline.contains("真实模型分支A"));
    assert!(outline.contains("真实模型分支C"));

    // 4. 真实调用图像模型生成 PNG 并验证真实字节打包进 .xmind
    let r = root(&mut s, 0);
    let ill = ok(
        &mut s,
        "ai.illustration",
        json!({ "topic": r, "style": "flat", "prompt": "红色方块图标", "width": 24, "height": 24 }),
    );
    assert_eq!(ill["modelUsed"], true);
    assert_eq!(ill["embedded"], true);
    assert_eq!(ill["width"], 24);
    assert_eq!(ill["height"], 24);
    let orig_src = ill["src"].as_str().unwrap().to_string();
    assert!(orig_src.starts_with("xap:resources/"));
    server.join().unwrap();

    // 5. #490 真实像素级移除图片背景，核验透明像素与前景像素，并验证保存重开与撤销恢复
    let rm = ok(
        &mut s,
        "ai.removeImageBackground",
        json!({ "topic": r, "tolerance": 36 }),
    );
    assert_eq!(rm["backgroundRemoved"], true);
    assert_eq!(rm["hasTransparency"], true);
    assert!(rm["transparentPixels"].as_u64().unwrap() >= 300);
    let nobg_src = rm["src"].as_str().unwrap().to_string();
    assert_ne!(nobg_src, orig_src);

    let xmind = dir.path("ai-images.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let mut reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let exported_png = dir.path("nobg.png");
    ok(
        &mut reopened,
        "export.saveTopicImage",
        json!({ "topic": r, "path": exported_png }),
    );
    let dec = image::load_from_memory(&std::fs::read(&exported_png).unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(dec.dimensions(), (24, 24));
    assert_eq!(dec.get_pixel(0, 0)[3], 0, "外围背景应变为透明");
    assert_eq!(
        dec.get_pixel(12, 12)[3],
        255,
        "中心前景红色方块应保持不透明"
    );
    assert_eq!(dec.get_pixel(12, 12)[0], 210);

    // 撤销去背应精确回到去背前原图 src
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &r, "image").unwrap()["src"], orig_src);

    // 6. 讨论模式下禁止任何 AI 写操作
    ok(&mut s, "ai.agent.discussion", json!({ "enabled": true }));
    assert!(run(&mut s, "ai.growIdeas", json!({ "topic": r })).is_err());
    assert!(run(&mut s, "ai.illustration", json!({ "topic": r })).is_err());
    assert!(run(&mut s, "ai.removeImageBackground", json!({ "topic": r })).is_err());
    ok(&mut s, "ai.agent.discussion", json!({ "enabled": false }));

    // 7. 无效链接 source=link 拒绝生成假大纲
    assert!(
        run(
            &mut s,
            "ai.createWithAI",
            json!({ "source": "link", "prompt": "not-a-valid-url" })
        )
        .is_err()
    );

    // 8. 服务端关闭 / 不可达时必须明确失败，绝不降级生成固定分支
    let before_count = s.doc().live_count();
    assert!(run(&mut s, "ai.growIdeas", json!({ "topic": r, "count": 2 })).is_err());
    assert_eq!(s.doc().live_count(), before_count);

    // 9. 本地进程适配器（protocol=command）端到端验证
    #[cfg(unix)]
    {
        ok(
            &mut s,
            "ai.provider",
            json!({
                "action": "configure",
                "protocol": "command",
                "command": "/bin/sh",
                "args": ["-c", "cat >/dev/null; printf '{\"text\":\"本地进程模型真实解释结果\"}'"],
                "model": "local-cli-agent",
                "timeoutMs": 3000
            }),
        );
        let exp = ok(
            &mut s,
            "ai.explain",
            json!({ "topic": r, "destination": "note" }),
        );
        assert_eq!(exp["modelUsed"], true);
        assert_eq!(exp["explanation"], "本地进程模型真实解释结果");
    }

    // 10. 清除提供方后 requireProvider=true 明确报错
    ok(&mut s, "ai.provider", json!({ "action": "clear" }));
    assert!(
        run(
            &mut s,
            "ai.illustration",
            json!({ "topic": r, "requireProvider": true })
        )
        .is_err()
    );
}
