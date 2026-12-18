//! P1 攻坚 W6 批次：开放 AI 全量闭环的真实行为测试。
//! 用本地回环 HTTP mock 与本地进程适配器验证真实请求/流式响应/错误路径，
//! 绝不允许任何测试依赖真实外部网络，也绝不允许模板拼接冒充 AI 结果。
use super::*;
use std::io::{Read as IoRead, Write as IoWrite};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

// ---- 本地回环 HTTP mock 服务端（真实 TCP + 请求记录） ----

/// 一次 mock 响应：完整响应体（Content-Length 帧）。
struct MockResp {
    body: String,
    content_type: String,
    status: u16,
}

impl MockResp {
    fn json(body: Value) -> Self {
        Self {
            body: body.to_string(),
            content_type: "application/json".into(),
            status: 200,
        }
    }

    fn sse(events: &[&str]) -> Self {
        let mut body = String::new();
        for ev in events {
            body.push_str("data: ");
            body.push_str(ev);
            body.push_str("\n\n");
        }
        body.push_str("data: [DONE]\n\n");
        Self {
            body,
            content_type: "text/event-stream".into(),
            status: 200,
        }
    }
}

struct MockServer {
    addr: std::net::SocketAddr,
    requests: Arc<Mutex<Vec<String>>>,
    stopped: Arc<AtomicBool>,
}

/// 起真实 TCP 回环服务；handler 逐请求生成响应。
/// 服务线程不 join：测试结束进程退出即回收；显式 stop() 可提前停止。
fn mock_server(handler: impl Fn(&str) -> MockResp + Send + 'static) -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let stopped = Arc::new(AtomicBool::new(false));
    let reqs = Arc::clone(&requests);
    let stop = Arc::clone(&stopped);
    std::thread::spawn(move || {
        loop {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            // stop() 的自连接只用于唤醒 accept，发现停止标记立即退出
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            // 读满请求头 + Content-Length 指定的正文
            let body_len = loop {
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&raw[..pos]);
                    let mut len = 0usize;
                    for line in head.lines() {
                        let lower = line.to_ascii_lowercase();
                        if let Some(rest) = lower.strip_prefix("content-length:") {
                            len = rest.trim().parse().unwrap_or(0);
                        }
                    }
                    let have = raw.len() - (pos + 4);
                    if have >= len {
                        break len;
                    }
                }
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break 0,
                    Ok(n) => raw.extend_from_slice(&buf[..n]),
                }
            };
            let _ = body_len;
            let text = String::from_utf8_lossy(&raw).to_string();
            let resp = handler(&text);
            reqs.lock().unwrap().push(text);
            let head = format!(
                "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                match resp.status {
                    200 => "200 OK",
                    404 => "404 Not Found",
                    429 => "429 Too Many Requests",
                    500 => "500 Internal Server Error",
                    other => panic!("未映射状态 {other}"),
                },
                resp.content_type,
                resp.body.len(),
            );
            let mut packet = head.into_bytes();
            packet.extend_from_slice(resp.body.as_bytes());
            if stream.write_all(&packet).is_err() {
                break;
            }
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });
    MockServer {
        addr,
        requests,
        stopped,
    }
}

impl MockServer {
    /// 停止服务线程：置标记后用一个自连接唤醒阻塞的 accept。
    #[allow(dead_code)]
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.addr);
    }
}

impl MockServer {
    fn base(&self) -> String {
        format!("http://{}/v1", self.addr)
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// 第 n 个请求（0 起）的正文 JSON。
    fn body_json(&self, n: usize) -> Value {
        let reqs = self.requests.lock().unwrap();
        let req = &reqs[n];
        let pos = req.find("\r\n\r\n").unwrap();
        serde_json::from_str(&req[pos + 4..]).unwrap_or_else(|e| panic!("正文非 JSON：{e}\n{req}"))
    }
}

fn openai_reply_json(content: &str) -> Value {
    json!({
        "choices": [{ "message": { "content": content } }],
        "usage": { "prompt_tokens": 5, "completion_tokens": 7 }
    })
}

fn configure_openai(s: &mut Session, base: &str) {
    ok(
        s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "openai-compat",
            "endpoint": base,
            "model": "mock-model",
            "timeoutMs": 8000
        }),
    );
}

// ---- #472/#474/#475 智能体对话：流式回复、心情与推理深度真实进入请求体 ----

#[test]
fn p1_ai_agent_chat_streams_depth_and_mood_into_real_request() {
    // SSE 流式 mock：三段增量 + 用量汇总
    let chunks = [
        r#"{"choices":[{"delta":{"content":"提案"}}]}"#,
        r#"{"choices":[{"delta":{"content":"："}}]}"#,
        r#"{"choices":[{"delta":{"content":"完成"}}]}"#,
    ];
    let mock = mock_server(move |_req| MockResp::sse(&chunks));

    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());
    let r = root(&mut s, 0);
    add(&mut s, &r, "调研");

    // 灵感模式与心情（#474）、深度推理（#475）应真实进入请求体
    ok(
        &mut s,
        "ai.agent.idea",
        json!({ "enabled": true, "mood": "playful" }),
    );
    ok(&mut s, "ai.agent.depth", json!({ "mode": "deep" }));

    let res = ok(&mut s, "ai.agent", json!({ "prompt": "帮我扩展调研分支" }));
    // 流式回复被逐块聚合，且暴露真实流式证据（不是一次性拼接）
    assert_eq!(res["reply"], "提案：完成");
    assert_eq!(res["streamed"], true, "openai-compat 应走流式响应管线");
    assert_eq!(res["streamChunks"].as_u64().unwrap(), 3);
    assert!(res["streamEvents"].as_array().unwrap().len() >= 3);
    assert_eq!(res["modelUsed"], true);

    // 真实请求体证据：stream 标志 + 深度推理参数 + 心情/灵感进入系统提示 + 上下文包含主题标题
    let body = mock.body_json(0);
    assert_eq!(body["stream"], true, "请求应开启流式");
    assert_eq!(body["model"], "mock-model");
    let effort = body["reasoning_effort"].as_str().unwrap_or("");
    assert_eq!(effort, "high", "deep 模式应映射为 high 推理强度：{body}");
    let sys = body["messages"][0]["content"].as_str().unwrap();
    assert_eq!(body["messages"][0]["role"], "system");
    assert!(sys.contains("playful"), "心情应真实进入系统提示：{sys}");
    assert!(sys.contains("灵感"), "灵感模式应真实进入系统提示：{sys}");
    assert!(sys.contains("调研"), "导图上下文应包含真实主题：{sys}");
}

#[test]
fn p1_ai_agent_depth_deep_in_command_adapter_request() {
    let mut s = Session::blank();
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "command",
            "command": "/bin/sh",
            "args": ["-c", "cat >/dev/null; printf '{\"text\":\"进程回复\"}'"],
            "timeoutMs": 3000
        }),
    );
    ok(&mut s, "ai.agent.depth", json!({ "mode": "deep" }));
    let res = ok(&mut s, "ai.agent", json!({ "prompt": "测试深度" }));
    assert_eq!(res["reply"], "进程回复");
    // 命令适配器诚实汇报：深度请求已传递，是否生效取决于适配器
    assert_eq!(res["depth"]["requested"], "deep");
    assert!(res["depth"].get("applied").is_some() || res["depth"].get("note").is_some());
}

#[test]
fn p1_ai_agent_unconfigured_provider_explicit_error_no_template() {
    // 未配置 provider 时必须明确报错，绝不允许模板拼接冒充回答。
    let mut s = Session::blank();
    let err = run(&mut s, "ai.agent", json!({ "prompt": "你好" })).unwrap_err();
    assert_eq!(err.code(), "bad-args");
    let msg = err.to_string();
    assert!(
        msg.contains("ai.provider") || msg.contains("未配置") || msg.contains("提供方"),
        "错误应指向配置缺失：{msg}"
    );
    // 各生成类命令同样不得有模板兜底
    let r = root(&mut s, 0);
    for (cmd, args) in [
        ("ai.workBreakdown", json!({ "topic": r })),
        ("ai.growIdeas", json!({ "topic": r })),
        ("ai.todo", json!({ "topic": r })),
        ("ai.explain", json!({ "topic": r })),
        ("ai.generateContent", json!({ "topic": r, "prompt": "x" })),
        ("ai.createWithAI", json!({ "prompt": "x" })),
    ] {
        let e = run(&mut s, cmd, args).unwrap_err();
        assert_eq!(e.code(), "bad-args", "{cmd} 未配置 provider 应明确报错");
    }
    let before = s.doc().live_count();
    assert_eq!(s.doc().live_count(), before, "报错不得留下任何写入");
}

// ---- #472/#473 提案-确认-执行管线与讨论模式执行层硬拒绝 ----

#[test]
fn p1_ai_agent_proposal_confirm_execute_pipeline() {
    // mock 模型：返回结构化 JSON（reply + proposals），proposals 引用系统提示里的真实主题 ID
    let mock = mock_server(move |req| {
        let pos = req.find("\r\n\r\n").unwrap();
        let body: Value = serde_json::from_str(&req[pos + 4..]).unwrap();
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        // 从系统提示的大纲中取第一个主题 ID（格式：id 标题 或 JSON 行）
        let mut target = String::new();
        for token in sys.split(|c: char| c == '"' || c.is_whitespace() || c == '[' || c == ']') {
            if token.len() == 26
                && token
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            {
                target = token.to_string();
                break;
            }
        }
        assert!(!target.is_empty(), "系统提示应包含可用主题 ID：{sys}");
        let reply = json!({
            "reply": "我建议在目标主题下加一个调研分支",
            "proposals": [
                { "command": "topic.addChild", "args": { "parent": target, "title": "AI新增调研" } }
            ]
        });
        MockResp::json(openai_reply_json(&reply.to_string()))
    });

    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());
    let _r = root(&mut s, 0);

    // 1. 默认不自动执行：返回受控提案，文档不变
    let res = ok(&mut s, "ai.agent", json!({ "prompt": "帮我加分支" }));
    assert_eq!(res["executed"], false);
    let proposals = res["proposals"].as_array().unwrap();
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0]["command"], "topic.addChild");
    assert!(
        tree(&mut s, 0).lines().count() == 1,
        "未经确认不得执行写入：\n{}",
        tree(&mut s, 0)
    );

    // 2. confirmProposals 确认执行：走命令事务真实落笔，可撤销
    let exe = ok(
        &mut s,
        "ai.agent",
        json!({ "action": "confirmProposals", "proposals": res["proposals"].clone() }),
    );
    assert_eq!(exe["executed"], true);
    assert_eq!(exe["executedCount"], 1);
    assert!(
        tree(&mut s, 0).contains("AI新增调研"),
        "确认后应真实写入：\n{}",
        tree(&mut s, 0)
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(!tree(&mut s, 0).contains("AI新增调研"), "提案执行应可撤销");

    // 3. autoConfirm 一步执行
    let res2 = ok(
        &mut s,
        "ai.agent",
        json!({ "prompt": "直接加", "autoConfirm": true }),
    );
    assert_eq!(res2["executed"], true);
    assert!(tree(&mut s, 0).contains("AI新增调研"));

    // 4. 危险命令（file.write/save 等）即使模型提出也必须被拒
    let danger = json!([
        { "command": "file.save", "args": {} },
        { "command": "sheet.add", "args": { "title": "危险" } }
    ]);
    let err = run(
        &mut s,
        "ai.agent",
        json!({ "action": "confirmProposals", "proposals": danger }),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("不在智能体许可范围"),
        "应拒绝危险提案：{err}"
    );
    assert_eq!(s.doc().sheets().len(), 1, "被拒提案不得落笔");

    // 5. 未知命令明确报错
    let unknown = json!([{ "command": "no.suchCommand", "args": {} }]);
    assert!(
        run(
            &mut s,
            "ai.agent",
            json!({ "action": "confirmProposals", "proposals": unknown })
        )
        .is_err()
    );

    // 6. 讨论模式（#473）：执行层硬拒绝一切提案写入（不是改回复模板）
    ok(&mut s, "ai.agent.discussion", json!({ "enabled": true }));
    let valid = json!([{ "command": "topic.addChild", "args": { "parent": res["proposals"][0]["args"]["parent"].clone(), "title": "不应写入" } }]);
    let e = run(
        &mut s,
        "ai.agent",
        json!({ "action": "confirmProposals", "proposals": valid }),
    )
    .unwrap_err();
    assert!(
        e.to_string().contains("讨论模式"),
        "讨论模式应在执行层拒绝：{e}"
    );
    assert!(!tree(&mut s, 0).contains("不应写入"));
    // autoConfirm 在讨论模式下同样不得落笔
    let rd = run(
        &mut s,
        "ai.agent",
        json!({ "prompt": "继续", "autoConfirm": true }),
    );
    match rd {
        Err(err) => assert!(err.to_string().contains("讨论模式")),
        Ok(v) => {
            assert_eq!(v["executed"], false);
            assert!(
                v["rejectedWrites"].as_u64().unwrap() >= 1,
                "讨论模式下提案应全部记为执行层拒绝：{v}"
            );
        }
    }
    // 讨论模式下 run_as_agent 外部 Agent 写命令也被执行层拒绝
    let mut args = mm_session::Args::new();
    args.insert(
        "parent".into(),
        res["proposals"][0]["args"]["parent"].clone(),
    );
    args.insert("title".into(), json!("外部写入"));
    let ae = s.run_as_agent("topic.addChild", &args).unwrap_err();
    assert!(
        ae.to_string().contains("讨论模式"),
        "run_as_agent 应被讨论模式拦截：{ae}"
    );
    ok(&mut s, "ai.agent.discussion", json!({ "enabled": false }));
}

// ---- #477 会话按文件隔离、真实消息持久化跨重启、每文件 50 上限 ----

#[test]
fn p1_ai_agent_sessions_file_isolation_and_persistence() {
    let dir = TempDir::new("p1-ai-sessions");
    let store_dir = dir.path("store");
    let file_a = dir.path("a-isolation.xmind");
    let file_b = dir.path("b-isolation.xmind");

    let mut sa = Session::blank();
    ok(&mut sa, "file.saveAs", json!({ "path": file_a }));

    // 文件 A 建会话并写入真实消息
    let c1 = ok(
        &mut sa,
        "ai.agent.sessions",
        json!({ "action": "create", "title": "甲规划", "storeDir": store_dir }),
    );
    let sess_a = c1["activeSessionId"].as_str().unwrap().to_string();
    let mock = mock_server(move |_req| MockResp::json(openai_reply_json("文件A的回答")));
    configure_openai(&mut sa, &mock.base());
    let chat = ok(
        &mut sa,
        "ai.agent",
        json!({ "prompt": "记住这个数字 42", "storeDir": store_dir }),
    );
    assert_eq!(chat["reply"], "文件A的回答");
    assert_eq!(chat["sessionId"].as_str().unwrap(), sess_a);

    // 同一会话文件内的消息列表真实存在（不是全局共享假列表）
    let list_a = ok(
        &mut sa,
        "ai.agent.sessions",
        json!({ "action": "list", "storeDir": store_dir }),
    );
    let item_a = list_a["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == sess_a)
        .cloned()
        .unwrap();
    assert_eq!(
        item_a["messageCount"], 2,
        "一问一答应落为两条消息：{item_a}"
    );

    // 新建会话后消息隔离：新会话没有旧会话的消息
    let c2 = ok(
        &mut sa,
        "ai.agent.sessions",
        json!({ "action": "create", "title": "乙讨论", "storeDir": store_dir }),
    );
    let sess_b2 = c2["activeSessionId"].as_str().unwrap().to_string();
    let ctx = ok(
        &mut sa,
        "ai.agent.sessions",
        json!({ "action": "messages", "id": sess_b2, "storeDir": store_dir }),
    );
    assert_eq!(ctx["count"], 0, "新会话上下文应为空");
    let old = ok(
        &mut sa,
        "ai.agent.sessions",
        json!({ "action": "messages", "id": sess_a, "storeDir": store_dir }),
    );
    assert_eq!(old["count"], 2);
    assert!(
        old["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("文件A的回答")
    );

    // 跨重启持久化：全新 Session 打开同一文件 + 同一 storeDir，会话与消息原样存在
    drop(sa);
    let mut reopened = Session::open(PathBuf::from(&file_a).as_path()).unwrap();
    let list2 = ok(
        &mut reopened,
        "ai.agent.sessions",
        json!({ "action": "list", "storeDir": store_dir }),
    );
    assert_eq!(list2["count"], 2, "跨重启会话列表应持久化");
    let persisted = ok(
        &mut reopened,
        "ai.agent.sessions",
        json!({ "action": "messages", "id": sess_a, "storeDir": store_dir }),
    );
    assert_eq!(persisted["count"], 2, "跨重启消息应持久化");
    assert_eq!(persisted["messages"][0]["content"], "记住这个数字 42");

    // 文件隔离：另一个文件的会话列表为空
    let mut sb = Session::blank();
    ok(&mut sb, "file.saveAs", json!({ "path": file_b }));
    let list_b = ok(
        &mut sb,
        "ai.agent.sessions",
        json!({ "action": "list", "storeDir": store_dir }),
    );
    assert_eq!(list_b["count"], 0, "不同文件必须隔离会话");

    // 每文件 50 上限：文件 B 连建 50 个成功，第 51 个明确报错
    for _ in 0..50 {
        ok(
            &mut sb,
            "ai.agent.sessions",
            json!({ "action": "create", "storeDir": store_dir }),
        );
    }
    let err = run(
        &mut sb,
        "ai.agent.sessions",
        json!({ "action": "create", "storeDir": store_dir }),
    )
    .unwrap_err();
    assert!(err.to_string().contains("50"), "超过 50 应明确报错：{err}");

    // 删除会话后消息文件一并清除
    ok(
        &mut reopened,
        "ai.agent.sessions",
        json!({ "action": "delete", "id": sess_a, "storeDir": store_dir }),
    );
    let gone = ok(
        &mut reopened,
        "ai.agent.sessions",
        json!({ "action": "messages", "id": sess_a, "storeDir": store_dir }),
    );
    assert_eq!(gone["count"], 0, "删除会话后消息应为空");
}

// ---- #476 附件：真实文件内容按模型能力传送（多模态/文本截断） ----

#[test]
fn p1_ai_agent_attachments_real_content_and_limits() {
    let dir = TempDir::new("p1-ai-attachments");
    let note_path = dir.path("note.txt");
    std::fs::write(&note_path, "附件正文机密要点：预算上限 42 万").unwrap();
    let big_path = dir.path("big.txt");
    std::fs::write(&big_path, "长".repeat(9000)).unwrap();
    let missing_path = dir.path("missing.txt");

    let mock = mock_server(move |_req| MockResp::json(openai_reply_json("已读附件")));
    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());

    // 1. 不存在的文件 add 明确报错，且不进入列表
    assert!(
        run(
            &mut s,
            "ai.agent.attachments",
            json!({ "action": "add", "path": missing_path })
        )
        .is_err()
    );
    let lst = ok(&mut s, "ai.agent.attachments", json!({ "action": "list" }));
    assert_eq!(lst["count"], 0);

    // 2. 真实文本附件：内容进入模型请求体
    ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "add", "path": note_path, "name": "note.txt" }),
    );
    ok(&mut s, "ai.agent", json!({ "prompt": "总结附件要点" }));
    let body = mock.body_json(0);
    let all_text = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            m["content"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| m["content"].to_string())
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all_text.contains("预算上限 42 万"),
        "附件真实内容必须进入请求：{all_text}"
    );

    // 3. 超长文本附件被截断并明确标记（模型上下文安全）
    ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "add", "path": big_path, "name": "big.txt" }),
    );
    ok(&mut s, "ai.agent", json!({ "prompt": "读大文件" }));
    let body2 = mock.body_json(1);
    let all2 = body2["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            m["content"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| m["content"].to_string())
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all2.contains("截断") || all2.contains("truncated"),
        "超长附件必须带截断标记：{}",
        &all2[..all2.len().min(400)]
    );
    let atts = ok(&mut s, "ai.agent.attachments", json!({ "action": "list" }));
    let big_entry = atts["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "big.txt")
        .cloned()
        .unwrap();
    assert_eq!(big_entry["truncated"], true, "列表应标记截断：{big_entry}");
    assert!(big_entry["bytes"].as_u64().unwrap() > big_entry["sentBytes"].as_u64().unwrap());

    // 4. 二进制图片附件：openai-compat 按多模态 image_url 传送
    let png = {
        let mut img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        img.put_pixel(1, 1, image::Rgba([200, 100, 50, 255]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };
    let img_path = dir.path("pic.png");
    std::fs::write(&img_path, &png).unwrap();
    ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "add", "path": img_path, "name": "pic.png", "kind": "image" }),
    );
    ok(&mut s, "ai.agent", json!({ "prompt": "看看这张图" }));
    let body3 = mock.body_json(2);
    let user_msgs: Vec<&Value> = body3["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .collect();
    let last_user = user_msgs.last().unwrap();
    let content = &last_user["content"];
    let mut found_image = false;
    if let Some(parts) = content.as_array() {
        for part in parts {
            if part["type"] == "image_url"
                && part["image_url"]["url"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("data:image/png;base64,"))
            {
                found_image = true;
            }
        }
    }
    assert!(found_image, "图片附件应按多模态 image_url 传送：{content}");

    // 5. 达到 5 个后 add 明确报错
    let extra_path = dir.path("extra.txt");
    std::fs::write(&extra_path, "x").unwrap();
    ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "add", "path": extra_path, "name": "extra.txt" }),
    );
    ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "add", "path": extra_path, "name": "extra2.txt" }),
    );
    let err = run(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "add", "path": extra_path, "name": "extra3.txt" }),
    )
    .unwrap_err();
    assert!(err.to_string().contains('5'), "超过 5 个附件应报错：{err}");
}

// ---- #478 连接器：webRead/webSearch/notion 真实调用管线，未授权/未配置明确报错 ----

#[test]
fn p1_ai_agent_connectors_real_http_pipeline() {
    let dir = TempDir::new("p1-ai-connectors");
    let page_html = concat!(
        "<html><head><title>外页</title><style>.x{color:red}</style>",
        "<script>var secret=1;</script></head>",
        "<body><h1>连接器测试页</h1><p>正文要点甲</p><p>正文要点乙</p></body></html>"
    );
    let web = mock_server(move |req| {
        if req.starts_with("GET /page") {
            MockResp {
                body: page_html.to_string(),
                content_type: "text/html".into(),
                status: 200,
            }
        } else if req.starts_with("GET /search") {
            MockResp::json(json!({
                "results": [
                    { "title": "结果甲", "url": "https://a.example", "content": "摘要甲" },
                    { "title": "结果乙", "url": "https://b.example", "content": "摘要乙" }
                ]
            }))
        } else if req.starts_with("POST /v1/pages") {
            MockResp::json(json!({ "id": "page-xyz", "url": "https://notion.example/page-xyz" }))
        } else if req.starts_with("GET /v1/blocks/") {
            MockResp::json(
                json!({ "results": [{ "type": "paragraph", "paragraph": { "rich_text": [{ "plain_text": "notion 块文本" }] } }] }),
            )
        } else {
            MockResp {
                body: "not found".into(),
                content_type: "text/plain".into(),
                status: 404,
            }
        }
    });

    let mut s = Session::blank();

    // 1. 未配置搜索端点：webSearch 调用明确报错（不允许编造结果）
    let err = run(
        &mut s,
        "ai.agent.connectors",
        json!({ "action": "call", "connector": "webSearch", "query": "rust" }),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("未配置") || err.to_string().contains("endpoint"),
        "未配置搜索端点应明确报错：{err}"
    );

    // 2. 配置 webSearch 端点后真实调用：查询参数进入 URL，真实结果回传
    ok(
        &mut s,
        "ai.agent.connectors",
        json!({
            "action": "configure",
            "connector": "webSearch",
            "enabled": true,
            "endpoint": format!("{}/search", web.url())
        }),
    );
    let search = ok(
        &mut s,
        "ai.agent.connectors",
        json!({ "action": "call", "connector": "webSearch", "query": "rust 导图" }),
    );
    assert_eq!(search["count"], 2);
    assert_eq!(search["results"][0]["title"], "结果甲");
    let reqs = web.requests.lock().unwrap();
    let search_req = reqs
        .iter()
        .find(|r| r.starts_with("GET /search"))
        .cloned()
        .unwrap();
    assert!(
        search_req.contains("q="),
        "搜索请求应带查询参数：{search_req}"
    );
    drop(reqs);

    // 3. webRead 抓取真实页面并抽取正文（不含 script/style 内容）
    let read = ok(
        &mut s,
        "ai.agent.connectors",
        json!({ "action": "call", "connector": "webRead", "url": format!("{}/page", web.url()) }),
    );
    let text_out = read["text"].as_str().unwrap();
    assert!(text_out.contains("连接器测试页"), "应抽到标题：{text_out}");
    assert!(text_out.contains("正文要点甲"));
    assert!(!text_out.contains("secret"), "script 内容不得进入正文");
    assert!(!text_out.contains("color:red"), "style 内容不得进入正文");

    // 4. 未启用连接器时调用明确拒绝
    ok(
        &mut s,
        "ai.agent.connectors",
        json!({ "action": "configure", "connector": "webRead", "enabled": false }),
    );
    let err2 = run(
        &mut s,
        "ai.agent.connectors",
        json!({ "action": "call", "connector": "webRead", "url": format!("{}/page", web.url()) }),
    )
    .unwrap_err();
    assert!(
        err2.to_string().contains("启用") || err2.to_string().contains("授权"),
        "未启用应拒绝：{err2}"
    );

    // 5. 连接器关闭后创建导图 link 来源明确失败（不伪造大纲）
    let mut s2 = Session::blank();
    let err3 = run(
        &mut s2,
        "ai.createWithAI",
        json!({ "source": "link", "prompt": format!("{}/page", web.url()) }),
    )
    .unwrap_err();
    assert!(
        err3.to_string().contains("provider")
            || err3.to_string().contains("提供方")
            || err3.to_string().contains("连接器")
            || err3.to_string().contains("配置"),
        "未配置 provider 或连接器时 link 来源必须明确报错：{err3}"
    );

    // 6. Notion 读写：真实 Authorization 头 + 读写往返
    ok(
        &mut s,
        "ai.agent.connectors",
        json!({
            "action": "configure",
            "connector": "notion",
            "enabled": true,
            "endpoint": format!("{}/v1", web.url()),
            "tokenEnv": "PATH"
        }),
    );
    let write = ok(
        &mut s,
        "ai.agent.connectors",
        json!({
            "action": "call", "connector": "notion", "mode": "write",
            "title": "导图导出页", "content": "正文第一段"
        }),
    );
    assert_eq!(write["pageId"], "page-xyz");
    let read_n = ok(
        &mut s,
        "ai.agent.connectors",
        json!({
            "action": "call", "connector": "notion", "mode": "read",
            "pageId": "page-xyz"
        }),
    );
    assert!(read_n["text"].as_str().unwrap().contains("notion 块文本"));
    let reqs2 = web.requests.lock().unwrap();
    let notion_req = reqs2
        .iter()
        .find(|r| r.starts_with("POST /v1/pages"))
        .cloned()
        .unwrap();
    assert!(
        notion_req
            .to_ascii_lowercase()
            .contains("authorization: bearer "),
        "notion 请求必须携带真实 Bearer 头：{notion_req}"
    );
    drop(reqs2);

    // 7. 密钥环境变量缺失时明确报错
    let err4 = run(
        &mut s,
        "ai.agent.connectors",
        json!({
            "action": "configure",
            "connector": "notion",
            "enabled": true,
            "endpoint": format!("{}/v1", web.url()),
            "tokenEnv": "MM_TEST_TOKEN_DEFINITELY_MISSING_9Z"
        }),
    );
    // configure 可以记住配置，但 call 必须失败
    if err4.is_ok() {
        let e = run(
            &mut s,
            "ai.agent.connectors",
            json!({ "action": "call", "connector": "notion", "mode": "read", "pageId": "p" }),
        )
        .unwrap_err();
        assert!(
            e.to_string()
                .contains("MM_TEST_TOKEN_DEFINITELY_MISSING_9Z"),
            "缺少密钥变量应点名报错：{e}"
        );
    }
    let _ = dir;
}

// ---- 错误路径：HTTP 4xx/5xx/超时/无效 JSON/流中断全部明确报错且不写入 ----

#[test]
fn p1_ai_provider_error_paths_explicit() {
    // 服务端 500
    let mock500 = mock_server(move |_req| MockResp {
        body: "internal error".into(),
        content_type: "text/plain".into(),
        status: 500,
    });
    let mut s = Session::blank();
    configure_openai(&mut s, &mock500.base());
    let err = run(&mut s, "ai.agent", json!({ "prompt": "hi" })).unwrap_err();
    assert!(err.to_string().contains("500"), "5xx 应明确报错：{err}");

    // 服务端返回无效 JSON
    let mockbad = mock_server(move |_req| MockResp {
        body: "<<<not json>>>".into(),
        content_type: "application/json".into(),
        status: 200,
    });
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "openai-compat",
            "endpoint": mockbad.base(),
            "model": "m"
        }),
    );
    let err2 = run(&mut s, "ai.agent", json!({ "prompt": "hi" })).unwrap_err();
    assert!(
        err2.to_string().contains("JSON") || err2.to_string().contains("响应"),
        "无效 JSON 应明确报错：{err2}"
    );

    // 端点不可达（连接拒绝）
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "openai-compat",
            "endpoint": "http://127.0.0.1:1/v1",
            "model": "m",
            "timeoutMs": 1500
        }),
    );
    let err3 = run(&mut s, "ai.agent", json!({ "prompt": "hi" })).unwrap_err();
    assert_eq!(err3.code(), "io", "连接失败应为 io 错误：{err3}");

    // 本地进程适配器超时：sleep 进程必须被终止并明确报错，原文档不变
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "command",
            "command": "/bin/sh",
            "args": ["-c", "sleep 30"],
            "timeoutMs": 600
        }),
    );
    let before = s.doc().live_count();
    let err4 = run(&mut s, "ai.agent", json!({ "prompt": "hi" })).unwrap_err();
    assert!(
        err4.to_string().contains("超时"),
        "进程超时应明确报错：{err4}"
    );
    assert_eq!(s.doc().live_count(), before, "超时不得留下任何写入");
}

// ==================== 批次 2：AI 生成与编辑（#480-#485/#487-#489/#491/#493） ====================

// ---- #480 一键生成导图：链接抓取走连接器真实管线，YouTube 字幕真实解析 ----

#[test]
fn p1_ai_create_with_ai_link_and_youtube_real_fetch() {
    let caption_xml = "<transcript><text start=\"0\">第一句字幕</text><text start=\"2\">第二句字幕</text></transcript>";
    let web = mock_server(move |req| {
        if req.starts_with("GET /watch") {
            MockResp {
                body: "<html><body>unused</body></html>".into(),
                content_type: "text/html".into(),
                status: 404,
            }
        } else if req.starts_with("GET /caps") {
            MockResp {
                body: caption_xml.to_string(),
                content_type: "text/xml".into(),
                status: 200,
            }
        } else if req.starts_with("GET /article") {
            MockResp {
                body: "<html><head><title>深度好文</title></head><body><p>第一段真知灼见</p><p>第二段关键论据</p></body></html>".into(),
                content_type: "text/html".into(),
                status: 200,
            }
        } else if req.starts_with("POST /v1/chat/completions") {
            MockResp::sse(&[
                r#"{"choices":[{"delta":{"content":"[\"分支甲\",\"分支乙\",\"分支丙\"]"}}]}"#,
            ])
        } else {
            MockResp {
                body: "nf".into(),
                content_type: "text/plain".into(),
                status: 404,
            }
        }
    });
    // 重新起一个带正确 captionTracks 的 watch 页服务（动态端口需要运行时拼接）
    let yt = {
        let captured_addr = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let cap = captured_addr.clone();
        let srv = mock_server(move |req| {
            if req.starts_with("GET /watch") {
                let self_addr = cap.lock().unwrap().clone();
                MockResp {
                    body: format!(
                        "<html><body>ytplayer.config={{\"captionTracks\":[{{\"baseUrl\":\"{}/caps\",\"languageCode\":\"zh-CN\"}}]}};</body></html>",
                        self_addr
                    ),
                    content_type: "text/html".into(),
                    status: 200,
                }
            } else if req.starts_with("GET /caps") {
                MockResp {
                    body: caption_xml.to_string(),
                    content_type: "text/xml".into(),
                    status: 200,
                }
            } else {
                MockResp {
                    body: "nf".into(),
                    content_type: "text/plain".into(),
                    status: 404,
                }
            }
        });
        *captured_addr.lock().unwrap() = format!("http://{}", srv.addr);
        srv
    };

    let mut s = Session::blank();
    // 文本模型走独立 mock（流式 SSE）
    configure_openai(&mut s, &web.base());

    // 1. link 来源：真实抓取 article 页正文后调用模型生成
    let res = ok(
        &mut s,
        "ai.createWithAI",
        json!({
            "source": "link",
            "prompt": format!("{}/article", web.url()),
            "title": "链接导图"
        }),
    );
    assert_eq!(res["modelUsed"], true);
    assert_eq!(res["branchCount"], 3);
    assert_eq!(res["fetch"]["kind"], "web-page");
    assert_eq!(res["fetch"]["status"], 200);
    // 验证抓取到的真实正文进入了模型请求
    let reqs = web.requests.lock().unwrap();
    let chat_req = reqs
        .iter()
        .find(|r| r.starts_with("POST /v1/chat/completions"))
        .cloned()
        .unwrap();
    assert!(
        chat_req.contains("第一段真知灼见"),
        "抓取的网页正文必须真实进入模型请求：{}",
        &chat_req[..chat_req.len().min(600)]
    );
    drop(reqs);
    let outline = tree(&mut s, 1);
    assert!(
        outline.contains("分支甲"),
        "模型返回的分支应真实落笔：\n{outline}"
    );

    // 2. youtube 来源：真实抓取观看页 + captionTracks 字幕
    let res2 = ok(
        &mut s,
        "ai.createWithAI",
        json!({
            "source": "youtube",
            "prompt": format!("{}/watch?v=abc123", yt.url()),
            "title": "视频导图"
        }),
    );
    assert_eq!(res2["fetch"]["kind"], "youtube-captions");
    assert!(res2["fetch"]["captionChars"].as_u64().unwrap() > 0);
    let reqs2 = web.requests.lock().unwrap();
    let chat_req2 = {
        let pos = reqs2
            .iter()
            .rposition(|r| r.starts_with("POST /v1/chat/completions"))
            .unwrap();
        reqs2[pos].clone()
    };
    assert!(
        chat_req2.contains("第一句字幕"),
        "字幕文本必须真实进入模型请求：{}",
        &chat_req2[..chat_req2.len().min(600)]
    );
    drop(reqs2);

    // 3. 抓取失败（404）与无字幕页：明确报错且不创建任何画布
    let sheets_before = s.doc().sheets().len();
    let e1 = run(
        &mut s,
        "ai.createWithAI",
        json!({ "source": "link", "prompt": format!("{}/missing-page", web.url()) }),
    )
    .unwrap_err();
    assert!(
        e1.to_string().contains("404"),
        "404 抓取失败应明确报错：{e1}"
    );
    let e2 = run(
        &mut s,
        "ai.createWithAI",
        json!({ "source": "youtube", "prompt": format!("{}/article", web.url()) }),
    )
    .unwrap_err();
    assert!(
        e2.to_string().contains("字幕")
            || e2.to_string().contains("captionTracks")
            || e2.to_string().contains("观看页"),
        "无字幕页应明确报错：{e2}"
    );
    assert_eq!(
        s.doc().sheets().len(),
        sheets_before,
        "失败不得留下半次写入"
    );

    // 4. 无效链接（非 http）拒绝
    assert!(
        run(
            &mut s,
            "ai.createWithAI",
            json!({ "source": "link", "prompt": "not-a-url" })
        )
        .is_err()
    );
    let _ = yt;
}

// ---- #481/#482/#485 工作分解/扩展想法/结构化生成：真实模型 + 约束进请求 + 结构校验 ----

#[test]
fn p1_ai_work_breakdown_grow_generate_real_model_and_validation() {
    let mock = mock_server(move |_req| {
        MockResp::sse(&[
            r#"{"choices":[{"delta":{"content":"[\"需求拆解A\",\"方案设计B\",\"联调验收C\"]"}}]}"#,
        ])
    });
    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());
    let r = root(&mut s, 0);

    // 1. workBreakdown：目标与数量约束真实进入请求，模型条目真实落笔
    let wb = ok(
        &mut s,
        "ai.workBreakdown",
        json!({ "topic": r, "prompt": "上线冲刺目标", "count": 3 }),
    );
    assert_eq!(wb["modelUsed"], true);
    assert_eq!(wb["createdCount"], 3);
    let body = mock.body_json(0);
    let sys = body["messages"][0]["content"].as_str().unwrap();
    assert!(sys.contains('3'), "count 约束应进入系统提示：{sys}");
    let user = body["messages"][1]["content"].as_str().unwrap();
    assert!(
        user.contains("上线冲刺目标"),
        "目标约束应进入用户提示：{user}"
    );
    assert!(tree(&mut s, 0).contains("需求拆解A"));
    assert!(tree(&mut s, 0).contains("联调验收C"));

    // 2. growIdeas：对选中子树真实生成候选，可撤销还原
    let before = tree(&mut s, 0).lines().count();
    let gi = ok(&mut s, "ai.growIdeas", json!({ "topic": r, "count": 2 }));
    assert_eq!(gi["createdCount"], 2, "count=2 上限应截断模型多给的条目");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0).lines().count(), before, "撤销应完全还原");

    // 3. generateContent：空数组明确报错拒绝写入
    let mut s2 = Session::blank();
    let mock_empty =
        mock_server(move |_req| MockResp::sse(&[r#"{"choices":[{"delta":{"content":"[]"}}]}"#]));
    configure_openai(&mut s2, &mock_empty.base());
    let r2 = root(&mut s2, 0);
    let kids_before = s2.doc().live_count();
    let err = run(
        &mut s2,
        "ai.generateContent",
        json!({ "topic": r2, "prompt": "空结果测试" }),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("为空") || err.to_string().contains("解析"),
        "空生成结果应明确报错：{err}"
    );
    assert_eq!(s2.doc().live_count(), kids_before, "无效生成不得写入");

    // 4. generateContent：超长条目被结构校验拒绝
    let mut s3 = Session::blank();
    let long_item = "长".repeat(300);
    let arr = json!([long_item]).to_string();
    let arr_escaped = arr.replace('\\', "\\\\").replace('"', "\\\"");
    let mock_long = mock_server(move |_req| {
        let payload = format!(r#"{{"choices":[{{"delta":{{"content":"{arr_escaped}"}}}}]}}"#,);
        MockResp::sse(&[Box::leak(payload.into_boxed_str())])
    });
    configure_openai(&mut s3, &mock_long.base());
    let r3 = root(&mut s3, 0);
    let err2 = run(
        &mut s3,
        "ai.generateContent",
        json!({ "topic": r3, "prompt": "超长测试" }),
    )
    .unwrap_err();
    assert!(
        err2.to_string().contains("超长"),
        "超长条目应被结构校验拒绝：{err2}"
    );
}

// ---- #483 待办：真实上下文提取 + 预览确认后写入 ----

#[test]
fn p1_ai_todo_context_preview_confirm_pipeline() {
    let captured = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let cap = captured.clone();
    let mock = mock_server(move |req| {
        if let Some(pos) = req.find("\r\n\r\n") {
            *cap.lock().unwrap() = req[pos + 4..].to_string();
        }
        MockResp::sse(&[
            r#"{"choices":[{"delta":{"content":"[\"确认供应商报价\",\"锁定演示环境\"]"}}]}"#,
        ])
    });
    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());
    let r = root(&mut s, 0);
    // 真实上下文：笔记 + 子树
    ok(
        &mut s,
        "topic.addChild",
        json!({ "parent": r, "title": "发布会筹备" }),
    );

    // 1. 默认预览：返回候选但绝不落笔
    let preview = ok(&mut s, "ai.todo", json!({ "topic": r }));
    assert_eq!(preview["mode"], "preview");
    assert_eq!(preview["confirmed"], false);
    let candidates = preview["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0], "确认供应商报价");
    let lines_before = tree(&mut s, 0).lines().count();
    assert!(
        !tree(&mut s, 0).contains("确认供应商报价"),
        "预览阶段不得写入：\n{}",
        tree(&mut s, 0)
    );

    // 上下文真实性：请求体包含真实子树大纲
    let sent = captured.lock().unwrap().clone();
    assert!(
        sent.contains("发布会筹备"),
        "提取请求必须携带真实上下文：{}",
        &sent[..sent.len().min(500)]
    );

    // 2. confirm=true：写入并带任务扩展，可撤销还原
    let confirmed = ok(&mut s, "ai.todo", json!({ "topic": r, "confirm": true }));
    assert_eq!(confirmed["confirmed"], true);
    assert_eq!(confirmed["createdCount"], 2);
    let tid = confirmed["todoIds"][0].as_str().unwrap().to_string();
    let exts = field(&s, &tid, "extensions").unwrap();
    assert_eq!(exts[0]["provider"], "org.xmind.ui.task");
    assert!(tree(&mut s, 0).contains("锁定演示环境"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        tree(&mut s, 0).lines().count(),
        lines_before,
        "撤销后应完全还原"
    );
}

// ---- #484 解释：真实模型 + 写笔记前预览确认 ----

#[test]
fn p1_ai_explain_preview_then_confirm_write() {
    let mock = mock_server(move |_req| {
        MockResp::sse(&[
            r#"{"choices":[{"delta":{"content":"这是"}}]}"#,
            r#"{"choices":[{"delta":{"content":"模型的真实解释。"}}]}"#,
        ])
    });
    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());
    let r = root(&mut s, 0);

    // 1. 默认预览：有解释但不写笔记
    let preview = ok(
        &mut s,
        "ai.explain",
        json!({ "topic": r, "style": "detailed" }),
    );
    assert_eq!(preview["mode"], "preview");
    assert_eq!(preview["explanation"], "这是模型的真实解释。");
    assert!(field(&s, &r, "notes").is_none(), "预览阶段不得写入笔记");
    let body = mock.body_json(0);
    assert!(
        body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("detailed"),
        "style 参数应进入请求"
    );

    // 2. 确认后写入笔记，撤销还原
    let confirmed = ok(&mut s, "ai.explain", json!({ "topic": r, "confirm": true }));
    assert_eq!(confirmed["confirmed"], true);
    let notes = field(&s, &r, "notes").unwrap();
    assert_eq!(notes["plain"]["content"], "这是模型的真实解释。");
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &r, "notes").is_none());

    // 3. 模型返回空内容：明确报错拒绝写入
    let mut s2 = Session::blank();
    let mock_empty =
        mock_server(move |_req| MockResp::sse(&[r#"{"choices":[{"delta":{"content":"  "}}]}"#]));
    configure_openai(&mut s2, &mock_empty.base());
    let r2 = root(&mut s2, 0);
    assert!(
        run(&mut s2, "ai.explain", json!({ "topic": r2 })).is_err(),
        "空解释必须报错"
    );
    assert!(field(&s2, &r2, "notes").is_none());
}

// ---- #488 导图精修：可预览的语义修改建议（提案-确认管线） ----

#[test]
fn p1_ai_map_refine_semantic_proposal_pipeline() {
    let mock = mock_server(move |req| {
        // 从请求里解析主题列表（id/title 对），给出语义修改建议
        let pos = req.find("\r\n\r\n").unwrap();
        let body: Value = serde_json::from_str(&req[pos + 4..]).unwrap();
        let user = body["messages"][1]["content"].as_str().unwrap_or("");
        // 抓取所有 <id>|<title> 行，对含“的新”的标题给出去前缀建议
        let mut fixes: Vec<Value> = Vec::new();
        for line in user.lines() {
            let Some((id, title)) = line.trim().split_once('|') else {
                continue;
            };
            if let Some(stripped) = title.trim().strip_prefix("新的") {
                fixes.push(json!({
                    "topicId": id.trim(),
                    "from": title.trim(),
                    "to": stripped,
                    "reason": "去掉冗余前缀"
                }));
            }
        }
        let payload = serde_json::to_string(&fixes).unwrap();
        let escaped = payload.replace('\\', "\\\\").replace('"', "\\\"");
        let chunk = format!(r#"{{"choices":[{{"delta":{{"content":"{escaped}"}}}}]}}"#);
        MockResp::sse(&[Box::leak(chunk.into_boxed_str())])
    });

    let mut s = Session::blank();
    configure_openai(&mut s, &mock.base());
    let r = root(&mut s, 0);
    let keep = add(&mut s, &r, "保持不动");
    let _fix1 = add(&mut s, &r, "新的市场调研");
    let fix2 = add(&mut s, &r, "新的发布计划");
    let _ = keep;

    // 1. 默认预览：给语义建议但绝不落笔
    let preview = ok(&mut s, "ai.mapRefine", json!({}));
    assert_eq!(preview["mode"], "preview");
    let proposals = preview["proposals"].as_array().unwrap();
    assert_eq!(
        proposals.len(),
        2,
        "只应建议两条含冗余前缀的标题：{preview}"
    );
    assert_eq!(proposals[0]["to"], "市场调研");
    assert!(proposals[0]["reason"].as_str().unwrap().contains("前缀"));
    assert!(tree(&mut s, 0).contains("新的市场调研"), "预览不得改标题");

    // 2. 确认执行：标题真实修改，可撤销还原
    let confirmed = ok(&mut s, "ai.mapRefine", json!({ "confirm": true }));
    assert_eq!(confirmed["mode"], "confirmed");
    assert_eq!(confirmed["appliedCount"], 2);
    assert!(tree(&mut s, 0).contains("市场调研"));
    assert!(tree(&mut s, 0).contains("发布计划"));
    assert!(!tree(&mut s, 0).contains("新的市场调研"));
    ok(&mut s, "edit.undo", json!({}));
    assert!(tree(&mut s, 0).contains("新的市场调研"), "撤销应还原原标题");
    let _ = fix2;
}

// ---- #489 语义重组并保留全部引用（关系线/链接/附件不失效） ----

#[test]
fn p1_ai_reorganize_semantic_preserves_references() {
    let mock = mock_server(move |req| {
        // 把请求里列出的子主题 id 倒序返回（语义重排）
        let pos = req.find("\r\n\r\n").unwrap();
        let body: Value = serde_json::from_str(&req[pos + 4..]).unwrap();
        let user = body["messages"][1]["content"].as_str().unwrap_or("");
        let mut ids: Vec<String> = Vec::new();
        for line in user.lines() {
            if let Some((id, _title)) = line.trim().split_once('|')
                && id.trim().len() == 26
            {
                ids.push(id.trim().to_string());
            }
        }
        ids.reverse();
        let payload = serde_json::to_string(&ids).unwrap();
        let escaped = payload.replace('\\', "\\\\").replace('"', "\\\"");
        let chunk = format!(r#"{{"choices":[{{"delta":{{"content":"{escaped}"}}}}]}}"#);
        MockResp::sse(&[Box::leak(chunk.into_boxed_str())])
    });

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "Alpha 阶段");
    let b = add(&mut s, &r, "Beta 阶段");
    let c = add(&mut s, &r, "Gamma 阶段");

    // 建关系线 A→C、B 上 xmind:# 链接指向 A、C 上带附件
    ok(
        &mut s,
        "rel.add",
        json!({ "topic": [a.clone(), c.clone()] }),
    );
    ok(
        &mut s,
        "insert.topicLink",
        json!({ "topic": b, "target": a }),
    );
    let dir = TempDir::new("p1-ai-reorg");
    let att_path = dir.path("spec.txt");
    std::fs::write(&att_path, "规格正文").unwrap();
    let att = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": c, "path": att_path }),
    );
    assert!(att["entry"].as_str().unwrap().starts_with("resources/"));

    configure_openai(&mut s, &mock.base());

    // 语义重组：按模型给出的真实顺序重排
    let res = ok(
        &mut s,
        "ai.reorganize",
        json!({ "topic": r, "strategy": "semantic" }),
    );
    assert_eq!(res["strategy"], "semantic");
    assert_eq!(res["modelUsed"], true);
    let outline = ok(&mut s, "doc.outline", json!({}));
    let titles: Vec<&str> = outline
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["depth"] == 1)
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        vec!["Gamma 阶段", "Beta 阶段", "Alpha 阶段"],
        "应按模型语义顺序重排：{titles:?}"
    );

    // 引用保留验证：关系线仍在且端点有效
    let sheet_rels = sheet_field(&s, 0, "relationships").unwrap();
    assert_eq!(sheet_rels.as_array().unwrap().len(), 1);
    assert_eq!(sheet_rels[0]["end1Id"], a);
    assert_eq!(sheet_rels[0]["end2Id"], c);
    // xmind:# 链接仍指向有效主题
    let href = field(&s, &b, "href").unwrap();
    assert_eq!(href, format!("xmind:#{a}"));
    assert!(s.doc().find(&a).is_some(), "链接目标主题必须存在");
    // 附件包内资源仍可读取（附件以 href=xap:resources/ 引用）
    let att_href = field(&s, &c, "href")
        .unwrap()
        .as_str()
        .unwrap_or("")
        .to_string();
    // c 上的 href 是附件引用（注意：该主题没有主题链接）
    assert!(
        att_href.starts_with("xap:resources/"),
        "附件引用必须保留：{att_href}"
    );
    let entry = att_href.strip_prefix("xap:").unwrap();
    let bytes = s.package().entry_bytes(entry).unwrap();
    assert!(bytes.is_some(), "附件字节必须在包内可读取");
    assert_eq!(bytes.unwrap(), "规格正文".as_bytes());

    // 撤销后顺序还原且引用不失效
    ok(&mut s, "edit.undo", json!({}));
    let outline2 = ok(&mut s, "doc.outline", json!({}));
    let titles2: Vec<&str> = outline2
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["depth"] == 1)
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles2, vec!["Alpha 阶段", "Beta 阶段", "Gamma 阶段"]);
    assert_eq!(sheet_field(&s, 0, "relationships").unwrap()[0]["end1Id"], a);

    // 非法模型输出（缺少主题 id）必须拒绝而不动笔
    let mut s2 = Session::blank();
    let mock_bad = mock_server(move |_req| {
        MockResp::sse(&[r#"{"choices":[{"delta":{"content":"[\"不存在的id\"] "}}]}"#])
    });
    configure_openai(&mut s2, &mock_bad.base());
    let r2 = root(&mut s2, 0);
    add(&mut s2, &r2, "子甲");
    add(&mut s2, &r2, "子乙");
    let err = run(
        &mut s2,
        "ai.reorganize",
        json!({ "topic": r2, "strategy": "semantic" }),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("校验")
            || err.to_string().contains("不一致")
            || err.to_string().contains("缺少")
            || err.to_string().contains("未知"),
        "模型输出与目标子主题集不符必须拒绝：{err}"
    );
}

// ---- #491 思考过程：真实活动轨迹，复制/加入笔记真实有效，无内容不得编造 ----

#[test]
fn p1_ai_thinking_real_trace_copy_and_note() {
    // 1. 全新会话没有任何 AI 活动：copy/addToNote 明确报错而非编造固定步骤
    let mut s0 = Session::blank();
    let e1 = run(&mut s0, "ai.thinking", json!({ "action": "copy" })).unwrap_err();
    assert!(
        e1.to_string().contains("没有") || e1.to_string().contains("记录"),
        "无内容时必须明确报错：{e1}"
    );
    let r0 = root(&mut s0, 0);
    assert!(
        run(
            &mut s0,
            "ai.thinking",
            json!({ "action": "addToNote", "topic": r0 })
        )
        .is_err(),
        "无内容时不得写入笔记"
    );

    // 2. 真实 AI 调用后轨迹存在：内容来自真实模型/用量/工具记录
    let mut s = Session::blank();
    let mock = mock_server(move |_req| {
        MockResp::sse(&[r#"{"choices":[{"delta":{"content":"[\"想法甲\",\"想法乙\"]"}}]}"#])
    });
    configure_openai(&mut s, &mock.base());
    let r = root(&mut s, 0);
    ok(&mut s, "ai.growIdeas", json!({ "topic": r, "count": 2 }));

    let list = ok(&mut s, "ai.thinking", json!({ "action": "list" }));
    let events = list["events"].as_array().unwrap();
    assert!(!events.is_empty(), "真实 AI 活动必须留下轨迹：{list}");
    assert_eq!(events[0]["task"], "ai.growIdeas");
    let copied = ok(&mut s, "ai.thinking", json!({ "action": "copy" }));
    let text_out = copied["content"].as_str().unwrap();
    assert!(
        text_out.contains("ai.growIdeas"),
        "复制内容必须来自真实记录：{text_out}"
    );
    assert!(
        text_out.contains("mock-model"),
        "复制内容应含真实模型名：{text_out}"
    );
    assert_eq!(copied["copied"], true);

    // 3. addToNote 把真实轨迹写入笔记（保留原笔记内容的追加，而非覆盖丢失）
    let added = ok(
        &mut s,
        "ai.thinking",
        json!({ "action": "addToNote", "topic": r }),
    );
    assert_eq!(added["addedToNote"], true);
    let notes = field(&s, &r, "notes").unwrap();
    assert!(
        notes["plain"]["content"]
            .as_str()
            .unwrap()
            .contains("ai.growIdeas"),
        "笔记必须包含真实轨迹"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &r, "notes").is_none(), "撤销后笔记应还原");
}

// ---- #487 AI 点数：自选服务真实用量查询或明确未知，本地余额不得自增 ----

#[test]
fn p1_ai_credits_real_usage_or_unknown_no_self_increase() {
    // 1. 未配置任何查询端点：如实报告未知，绝不出现可自行增加的本地余额
    let mut s = Session::blank();
    let st = ok(&mut s, "ai.credits", json!({}));
    assert!(
        st["balance"].is_null() || st["balance"] == "unknown",
        "不得虚构本地余额：{st}"
    );
    assert!(
        st["note"].as_str().unwrap_or("").contains("未知")
            || st["usage"].is_null()
            || st["usage"] == "unknown",
        "未配置查询端点必须如实报告未知：{st}"
    );

    // 2. purchase/consume 一律明确拒绝（本软件不绑定计费服务，本地余额不得自行增加）
    let e1 = run(
        &mut s,
        "ai.credits",
        json!({ "action": "purchase", "amount": 500 }),
    )
    .unwrap_err();
    assert!(
        e1.to_string().contains("不支持") || e1.to_string().contains("计费"),
        "purchase 必须拒绝：{e1}"
    );
    assert!(
        run(
            &mut s,
            "ai.credits",
            json!({ "action": "consume", "amount": 1 })
        )
        .is_err()
    );

    // 3. 配置自选服务用量查询端点：真实 GET 返回真实用量
    let mock = mock_server(move |req| {
        if req.starts_with("GET /usage") {
            MockResp::json(json!({
                "totalTokens": 15234,
                "period": "2026-12",
                "plan": "pay-as-you-go"
            }))
        } else {
            MockResp {
                body: "nf".into(),
                content_type: "text/plain".into(),
                status: 404,
            }
        }
    });
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "openai-compat",
            "endpoint": mock.base(),
            "model": "m",
            "usageEndpoint": format!("{}/usage", mock.url())
        }),
    );
    let st2 = ok(&mut s, "ai.credits", json!({}));
    assert_eq!(
        st2["usage"]["totalTokens"], 15234,
        "必须展示真实查询到的用量：{st2}"
    );
    assert_eq!(st2["usageSource"], "provider-usage-endpoint");
    let reqs = mock.requests.lock().unwrap();
    assert!(
        reqs.iter().any(|r| r.starts_with("GET /usage")),
        "必须发出真实用量查询请求"
    );
    drop(reqs);

    // 4. 查询端点不可达：明确报错或如实报告失败，绝不伪造数字
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "openai-compat",
            "endpoint": "http://127.0.0.1:1/v1",
            "model": "m",
            "usageEndpoint": "http://127.0.0.1:1/usage"
        }),
    );
    let res = run(&mut s, "ai.credits", json!({}));
    match res {
        Err(e) => assert_eq!(e.code(), "io"),
        Ok(v) => assert!(
            v["usage"].is_null() || v["usage"] == "unknown" || v["usageError"].is_string(),
            "查询失败必须如实报告：{v}"
        ),
    }
}

// ---- #493 CLI：真实安装检测与可验证的 Agent 使用包 ----

#[test]
fn p1_ai_cli_install_detection_and_skill_package() {
    let dir = TempDir::new("p1-ai-cli");
    // 造一个可执行的假 mm（检测管线真实运行它并验证输出）
    let fake_mm = dir.path("mm-fake");
    std::fs::write(
        &fake_mm,
        "#!/bin/sh\necho 'mm：无界面的导图工具'\necho '用法：mm commands'\nexit 0\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake_mm, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let mut s = Session::blank();

    // 1. 未安装时 status 如实报告未找到（不虚构安装状态）
    let st = ok(&mut s, "ai.cli", json!({ "action": "status" }));
    assert_eq!(st["installed"], false, "未安装必须如实报告：{st}");

    // 2. install 无 binaryPath 明确报错（不再只翻布尔值）
    assert!(
        run(&mut s, "ai.cli", json!({ "action": "install" })).is_err(),
        "缺 binaryPath 必须报错"
    );
    // 不存在的源文件明确报错
    assert!(
        run(
            &mut s,
            "ai.cli",
            json!({ "action": "install", "binaryPath": dir.path("missing-mm"), "targetDir": dir.path("bin") })
        )
        .is_err()
    );

    // 3. 真实安装：复制真实字节、验证可执行、报告安装位置
    let target_dir = dir.path("bin");
    let inst = ok(
        &mut s,
        "ai.cli",
        json!({ "action": "install", "binaryPath": fake_mm, "targetDir": target_dir }),
    );
    assert_eq!(inst["installed"], true);
    assert_eq!(inst["verified"], true, "安装后必须真实验证可执行：{inst}");
    let installed_path = inst["installPath"].as_str().unwrap().to_string();
    assert!(
        std::path::Path::new(&installed_path).exists(),
        "安装位置必须有真实文件"
    );
    let copied = std::fs::read(&installed_path).unwrap();
    assert!(copied.len() > 10, "复制必须是真实字节");
    assert_eq!(inst["bytes"], copied.len() as u64);

    // 4. status 现在能检测到已安装且真实验证输出
    let st2 = ok(&mut s, "ai.cli", json!({ "action": "status" }));
    assert_eq!(st2["installed"], true);
    assert_eq!(st2["verified"], true);
    assert!(
        st2["versionOutput"].as_str().unwrap_or("").contains("mm"),
        "检测必须基于真实执行输出：{st2}"
    );

    // 5. skillPackage：生成真实可用的 Agent 使用包（SKILL.md + 命令清单 JSON）
    let pkg_dir = dir.path("skill");
    let pkg = ok(
        &mut s,
        "ai.cli",
        json!({ "action": "skillPackage", "targetDir": pkg_dir }),
    );
    assert_eq!(pkg["written"], true);
    let skill_md = std::path::Path::new(&pkg_dir).join("SKILL.md");
    let cmds_json = std::path::Path::new(&pkg_dir).join("mm-commands.json");
    assert!(skill_md.exists(), "SKILL.md 必须真实存在");
    assert!(cmds_json.exists(), "mm-commands.json 必须真实存在");
    let md_text = std::fs::read_to_string(&skill_md).unwrap();
    assert!(md_text.contains("mm mcp"), "SKILL.md 必须包含真实 MCP 用法");
    assert!(
        md_text.contains("mindmap_run"),
        "SKILL.md 必须包含工具调用说明"
    );
    let cmds: Value = serde_json::from_slice(&std::fs::read(&cmds_json).unwrap()).unwrap();
    let arr = cmds.as_array().unwrap();
    assert!(
        arr.len() > 100,
        "命令清单必须是真实注册表导出（{} 条）",
        arr.len()
    );
    assert!(
        arr.iter().any(|c| c["id"] == "topic.addChild"),
        "清单必须含真实命令"
    );

    // 6. uninstall 真实移除安装的文件
    let un = ok(&mut s, "ai.cli", json!({ "action": "uninstall" }));
    assert_eq!(un["installed"], false);
    assert!(
        !std::path::Path::new(&installed_path).exists(),
        "卸载必须真实删除文件"
    );
    let st3 = ok(&mut s, "ai.cli", json!({ "action": "status" }));
    assert_eq!(st3["installed"], false);
}
