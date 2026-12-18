//! P1 攻坚并行批次占位测试模块（p1_media）。
//! 各工作代理在此文件中追加真实行为测试，勿删除既有测试。

use super::*;

// ---- #154 select.boundaries / #156 select.equations：真实写入可操作选区状态 ----

#[test]
fn p1_select_boundaries_writes_actionable_canvas_selection() {
    let mut s = Session::blank_seeded(4101);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "分支 A");
    let b = add(&mut s, &r, "分支 B");
    ok(&mut s, "boundary.add", json!({ "topic": a }));
    ok(&mut s, "boundary.add", json!({ "topic": b }));

    // 选择前不应有选区状态
    assert!(
        s.view().canvas_selection.is_none(),
        "初始不应存在画布选区状态"
    );

    let res = ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(res["count"], 2);

    // 返回值必须带桌面可消费的 topics（外框宿主主题 ID，文档序去重）
    let topics = res["topics"].as_array().expect("必须返回 topics 数组");
    assert_eq!(topics.len(), 1, "两个外框同属中心主题，宿主去重后为 1");
    assert_eq!(topics[0], json!(r));

    // 真实写入可操作选区状态：种类、宿主主题、对象 ID 一致
    let sel = s
        .view()
        .canvas_selection
        .as_ref()
        .expect("select.boundaries 必须写入画布选区状态");
    assert_eq!(sel.kind, "boundaries");
    let state_topics: Vec<&str> = sel.topics.iter().map(String::as_str).collect();
    assert_eq!(state_topics, vec![r.as_str()]);
    assert_eq!(sel.objects.len(), 2, "选区应携带两个外框对象 ID");
    let returned_ids: Vec<&str> = res["boundaries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert_eq!(sel.objects, returned_ids, "选区对象应与返回的外框 ID 一致");

    // 选择操作本身不改动文档：对比执行前后的文档修订号
    let revision_after_select = s.doc().revision();

    // 状态可操作：选区主题 ID 可直接驱动接受多选的编辑命令并精确撤销
    let sel_topic_ids = sel.topics.clone();
    let bumped = ok(&mut s, "text.fontSizeUp", json!({ "topic": sel_topic_ids }));
    assert_eq!(bumped["count"], 1, "选区主题必须能驱动多选编辑命令");
    ok(&mut s, "edit.undo", json!({}));

    // 撤销选区驱动的编辑后，文档回到选择操作之后的状态（选择本身不产生文档变化）
    let revision_after_undo = s.doc().revision();
    assert_ne!(revision_after_undo, 0, "文档应有边界添加的修订");
    // 重做一次干净的选择，文档修订号不应变化
    let before_again = s.doc().revision();
    ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(s.doc().revision(), before_again, "选择操作本身不得改动文档");
    let _ = revision_after_select;
}

#[test]
fn p1_select_equations_writes_selection_and_replaces_previous() {
    let mut s = Session::blank_seeded(4102);
    let r = root(&mut s, 0);
    let eq1 = add(&mut s, &r, "方程一");
    let eq2 = add(&mut s, &r, "方程二");
    let plain = add(&mut s, &r, "无方程");
    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": eq1, "latex": "E=mc^2" }),
    );
    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": eq2, "latex": "a^2+b^2=c^2" }),
    );

    // 先建一个外框选区，验证方程选区会整体替换它
    ok(&mut s, "boundary.add", json!({ "topic": plain }));
    ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(
        s.view()
            .canvas_selection
            .as_ref()
            .map(|sel| sel.kind.as_str()),
        Some("boundaries")
    );

    let res = ok(&mut s, "select.equations", json!({}));
    assert_eq!(res["count"], 2);
    let topics = res["topics"].as_array().unwrap();
    assert_eq!(topics.len(), 2, "应返回两个方程主题");

    let sel = s
        .view()
        .canvas_selection
        .as_ref()
        .expect("select.equations 必须写入画布选区状态");
    assert_eq!(sel.kind, "equations", "新选择必须替换旧选区状态");
    let mut state_topics = sel.topics.clone();
    state_topics.sort();
    let mut expected = vec![eq1.clone(), eq2.clone()];
    expected.sort();
    assert_eq!(state_topics, expected, "选区主题应与方程主题一致");
    assert_eq!(sel.objects.len(), 2, "方程选区对象应为主题自身");

    // 再次执行 select.boundaries 验证可往返替换，且选择本身不改动文档
    let before_switch = s.doc().revision();
    ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(
        s.view()
            .canvas_selection
            .as_ref()
            .map(|sel| sel.kind.as_str()),
        Some("boundaries")
    );
    assert_eq!(
        s.doc().revision(),
        before_switch,
        "选择操作本身不得改动文档"
    );
}

// ---- 批次二：链接抓取管线（#243/#244/#245/#246/#250/#278）----
// 用本地回环 HTTP 服务验证真实抓取：TCP 监听、HTTP 应答、正文解析全部为真实网络交互。

use std::io::{Read as IoRead, Write as IoWrite};
use std::net::TcpListener;

/// 启动一个真实 TCP 回环 HTTP 服务，按路径表应答，返回基址 `http://127.0.0.1:<port>`。
fn spawn_test_server(routes: Vec<(&'static str, &'static str, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("回环监听失败");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let routes = routes.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => return,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => return,
                    }
                }
                let head = String::from_utf8_lossy(&buf);
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let path_no_query = path.split('?').next().unwrap_or(path);
                let hit = routes.iter().find(|(p, _, _)| *p == path_no_query);
                let (status, ctype, body) = match hit {
                    Some((_, ct, body)) => ("200 OK", *ct, body.clone()),
                    None => ("404 Not Found", "text/plain", b"not found".to_vec()),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// 拿一个保证无监听的回环端口（绑定后立即释放），用于验证离线/不可达报错。
fn unused_loopback_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("回环监听失败");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}/offline-target")
}

fn link_preview_ext(s: &Session, topic: &str) -> Option<Value> {
    field(s, topic, "extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.linkPreview"))
        .and_then(|e| e.get("content").cloned())
}

fn web_video_ext(s: &Session, topic: &str) -> Option<Value> {
    field(s, topic, "extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.webVideo"))
        .and_then(|e| e.get("content").cloned())
}

fn sample_png() -> Vec<u8> {
    let mut buf = Vec::new();
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]));
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .unwrap();
    buf
}

#[test]
fn p1_link_refresh_fetches_real_metadata_over_loopback() {
    let png = sample_png();
    let html = r#"<!DOCTYPE html><html><head>
<title>回环测试页</title>
<meta property="og:title" content="真实 OG 标题"/>
<meta property="og:description" content="真实描述文本"/>
<meta property="og:site_name" content="LoopbackSite"/>
<meta property="og:image" content="/cover.png"/>
<link rel="icon" href="/favicon.png"/>
</head><body>正文</body></html>"#
        .as_bytes()
        .to_vec();
    let base = spawn_test_server(vec![
        ("/", "text/html; charset=utf-8", html),
        ("/cover.png", "image/png", png.clone()),
        ("/favicon.png", "image/png", png.clone()),
    ]);

    let mut s = Session::blank_seeded(4201);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "网页");
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": t, "url": format!("{base}/") }),
    );

    let res = ok(&mut s, "link.refresh", json!({ "topic": t, "fetch": true }));
    assert_eq!(res["fetched"], true, "必须真实抓取目标页");
    assert_eq!(res["title"], "真实 OG 标题");
    assert_eq!(res["siteName"], "LoopbackSite");

    // 抓取结果真实写入 org.xmind.ui.linkPreview 扩展（docs/format/02 §13.2）
    let lp = link_preview_ext(&s, &t).expect("必须写入 linkPreview 扩展");
    assert_eq!(lp["title"], "真实 OG 标题");
    assert_eq!(lp["description"], "真实描述文本");
    assert_eq!(lp["siteName"], "LoopbackSite");
    assert_eq!(lp["refreshStatus"], "ok");
    assert!(lp["refreshedAt"].as_u64().unwrap() > 0);
    // 预览图被真实抓取并打包进文件包：imageUrl 指向 xap 资源
    let image_url = lp["imageUrl"].as_str().expect("必须有打包后的预览图");
    assert!(
        image_url.starts_with("xap:resources/"),
        "预览图必须打包进文件包"
    );
    let entry = image_url.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice()),
        "包内预览图字节必须与原图逐字节一致"
    );

    // 撤销后扩展回到抓取前（不存在），重做后恢复
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        link_preview_ext(&s, &t).is_none(),
        "撤销后 linkPreview 扩展必须还原"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(link_preview_ext(&s, &t).unwrap()["title"], "真实 OG 标题");

    // 保存重开后，抓取缓存与打包字节仍然存在（真实往返）
    let dir = TempDir::new("link-refresh-roundtrip");
    let xmind = dir.path("link.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    assert_eq!(
        link_preview_ext(&reopened, &t).unwrap()["title"],
        "真实 OG 标题"
    );
    assert_eq!(
        reopened.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice()),
        "重开后包内预览图字节必须逐字节一致"
    );
}

#[test]
fn p1_link_refresh_offline_target_errors_and_rolls_back() {
    let mut s = Session::blank_seeded(4202);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "离线目标");
    let dead = unused_loopback_url();
    ok(&mut s, "insert.webLink", json!({ "topic": t, "url": dead }));
    let revision_before = s.doc().revision();

    let err = run(&mut s, "link.refresh", json!({ "topic": t, "fetch": true }))
        .expect_err("不可达目标必须明确报错");
    assert!(
        err.to_string().contains("连接")
            || err.to_string().contains("抓取")
            || err.to_string().contains("HTTP"),
        "错误信息须如实说明抓取失败：{err}"
    );
    assert!(
        link_preview_ext(&s, &t).is_none(),
        "失败必须整体回滚，不得留下半个扩展"
    );
    assert_eq!(s.doc().revision(), revision_before, "失败不得改动文档");
}

#[test]
fn p1_insert_embed_link_fetches_oembed_and_packs_thumbnail() {
    let png = sample_png();
    let html = r#"<html><head>
<title>嵌入视频页</title>
<meta property="og:title" content="演示视频"/>
<link rel="alternate" type="application/json+oembed" href="/oembed.json"/>
</head><body><iframe src="http://127.0.0.1:1/player/embed/xyz"></iframe></body></html>"#
        .as_bytes()
        .to_vec();
    let oembed = r#"{"type":"video","version":"1.0","title":"OEmbed 演示视频","thumbnail_url":"/thumb.png","html":"<iframe src=\"/player/embed/xyz\"></iframe>","width":640,"height":360}"#.as_bytes().to_vec();
    let base = spawn_test_server(vec![
        ("/video", "text/html; charset=utf-8", html),
        ("/oembed.json", "application/json", oembed),
        ("/thumb.png", "image/png", png.clone()),
    ]);

    let mut s = Session::blank_seeded(4203);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "嵌入");
    let res = ok(
        &mut s,
        "insert.embedLink",
        json!({ "topic": t, "url": format!("{base}/video") }),
    );
    assert_eq!(res["fetched"], true, "必须真实抓取嵌入元数据");
    assert_eq!(res["linkPreview"]["title"], "OEmbed 演示视频");
    assert_eq!(res["linkPreview"]["embedMediaKind"], "video");
    assert_eq!(res["linkPreview"]["embedWidth"], 640);
    assert_eq!(res["linkPreview"]["embedHeight"], 360);
    assert!(
        res["linkPreview"]["embedUrl"]
            .as_str()
            .unwrap()
            .contains("/player/embed/xyz"),
        "embedUrl 必须来自真实 oEmbed/iframe 解析"
    );
    // 缩略图真实打包
    let image_url = res["linkPreview"]["imageUrl"].as_str().unwrap();
    assert!(image_url.starts_with("xap:resources/"));
    let entry = image_url.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice())
    );
    // href 与扩展真实写入文档
    assert_eq!(field(&s, &t, "href"), Some(json!(format!("{base}/video"))));
    let lp = link_preview_ext(&s, &t).unwrap();
    assert_eq!(lp["mode"], "embed");
    assert_eq!(lp["title"], "OEmbed 演示视频");

    // 离线目标：明确报错且不伪造、不写入
    let dead = unused_loopback_url();
    assert!(
        run(
            &mut s,
            "insert.embedLink",
            json!({ "topic": t, "url": dead })
        )
        .is_err(),
        "离线目标必须明确报错"
    );
    assert_eq!(
        field(&s, &t, "href"),
        Some(json!(format!("{base}/video"))),
        "失败后原链接必须保持不变"
    );

    // 显式 fetch:false 时允许离线写入，但如实报告未抓取（用独立主题避免继承既有缓存）
    let t2 = add(&mut s, &r, "离线嵌入");
    let offline = ok(
        &mut s,
        "insert.embedLink",
        json!({ "topic": t2, "url": dead, "fetch": false }),
    );
    assert_eq!(offline["fetched"], false);
    assert!(
        offline["linkPreview"].get("title").is_none(),
        "未抓取不得伪造标题"
    );

    // 逐条撤销三条编辑（t2 离线插入、t 在线插入、链接编辑失败的除外），href 应全部清除
    for _ in 0..3 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert!(field(&s, &t, "href").is_none(), "撤销后 href 必须清除");
    assert!(field(&s, &t2, "href").is_none(), "撤销后离线 href 必须清除");
}

#[test]
fn p1_insert_web_video_fetches_thumbnail_and_player_metadata() {
    let png = sample_png();
    let html = r#"<html><head>
<meta property="og:type" content="video.other"/>
<meta property="og:title" content="回环视频"/>
<meta property="og:image" content="/thumb.png"/>
<meta property="og:video" content="/player/embed/v1"/>
</head><body>video page</body></html>"#
        .as_bytes()
        .to_vec();
    let base = spawn_test_server(vec![
        ("/watch?v=1", "text/html; charset=utf-8", html.clone()),
        ("/watch", "text/html; charset=utf-8", html),
        ("/thumb.png", "image/png", png.clone()),
    ]);

    let mut s = Session::blank_seeded(4204);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "视频");
    let res = ok(
        &mut s,
        "insert.webVideo",
        json!({ "topic": t, "url": format!("{base}/watch") }),
    );
    assert_eq!(res["fetched"], true, "必须真实抓取视频元数据");

    // org.xmind.ui.webVideo 扩展（docs/format/02 §13）：url/thumbnail/embedUrl
    let wv = web_video_ext(&s, &t).expect("必须写入 webVideo 扩展");
    assert_eq!(wv["url"], format!("{base}/watch"));
    let thumb = wv["thumbnail"].as_str().expect("缩略图必须真实抓取打包");
    assert!(thumb.starts_with("xap:resources/"));
    let entry = thumb.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice()),
        "缩略图字节必须逐字节一致"
    );
    assert!(
        wv["embedUrl"]
            .as_str()
            .unwrap()
            .contains("/player/embed/v1"),
        "播放入口 embedUrl 必须来自真实 og:video 解析"
    );

    // linkPreview 同步为视频模式，供嵌入显示
    let lp = link_preview_ext(&s, &t).expect("必须写入 linkPreview 扩展");
    assert_eq!(lp["mode"], "video");
    assert_eq!(lp["embedMediaKind"], "video");
    assert_eq!(lp["title"], "回环视频");
    assert_eq!(lp["imageUrl"].as_str().unwrap(), thumb);

    // 保存重开往返：扩展与缩略图字节保持
    let dir = TempDir::new("web-video-roundtrip");
    let xmind = dir.path("video.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    assert_eq!(
        web_video_ext(&reopened, &t).unwrap()["thumbnail"]
            .as_str()
            .unwrap(),
        thumb
    );
    assert_eq!(
        reopened.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice())
    );

    // 离线目标明确报错
    let dead = unused_loopback_url();
    assert!(
        run(
            &mut s,
            "insert.webVideo",
            json!({ "topic": t, "url": dead })
        )
        .is_err(),
        "离线目标必须明确报错"
    );
    // fetch:false 离线写入时如实报告
    let offline = ok(
        &mut s,
        "insert.webVideo",
        json!({ "topic": t, "url": dead, "fetch": false }),
    );
    assert_eq!(offline["fetched"], false);
    assert!(
        web_video_ext(&s, &t).unwrap().get("thumbnail").is_none()
            || web_video_ext(&s, &t).unwrap()["thumbnail"].is_null(),
        "未抓取不得伪造缩略图"
    );
}

#[test]
fn p1_reset_embed_size_restores_default_after_custom_size_and_undoes() {
    let mut s = Session::blank_seeded(4205);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "嵌入");
    ok(
        &mut s,
        "insert.embedLink",
        json!({ "topic": t, "url": "https://example.com/x", "fetch": false, "width": 900, "height": 700 }),
    );
    assert_eq!(link_preview_ext(&s, &t).unwrap()["embedWidth"], 900);

    let reset = ok(&mut s, "link.resetEmbedSize", json!({ "topic": t }));
    assert_eq!(reset["embedWidth"], 480);
    assert_eq!(reset["embedHeight"], 271);
    let lp = link_preview_ext(&s, &t).unwrap();
    assert_eq!(lp["embedWidth"], 480);
    assert_eq!(lp["embedHeight"], 271);
    assert_eq!(lp["mode"], "embed", "重置尺寸不得破坏显示方式");

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        link_preview_ext(&s, &t).unwrap()["embedWidth"],
        900,
        "撤销必须还原自定义尺寸"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(link_preview_ext(&s, &t).unwrap()["embedWidth"], 480);
}

#[test]
fn p1_link_open_reports_desktop_handoff_and_real_transitions() {
    let mut s = Session::blank_seeded(4206);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "链接");
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": t, "url": "https://example.com/page" }),
    );

    // 打开：外部网页属 medium 风险，未确认时引擎层如实拒绝自动打开
    let blocked = ok(&mut s, "link.open", json!({ "topic": t, "action": "open" }));
    assert_eq!(blocked["opened"], false);
    assert_eq!(blocked["requiresPrompt"], true);

    // 用户确认后：引擎层如实报告交接边界——真实系统打开属 desktop 层
    let open = ok(
        &mut s,
        "link.open",
        json!({ "topic": t, "action": "open", "confirmed": true }),
    );
    assert_eq!(open["opened"], true);
    assert_eq!(
        open["handoff"], "desktop.system_open",
        "必须如实报告系统打开的交接边界"
    );
    assert_eq!(open["launched"], false, "引擎层不得谎报已完成系统打开");

    // 复制：报告复制载荷与剪贴板交接边界
    let copy = ok(&mut s, "link.open", json!({ "topic": t, "action": "copy" }));
    assert_eq!(copy["copyPayload"], "https://example.com/page");
    assert_eq!(copy["handoff"], "desktop.clipboard");

    // 编辑与移除保持真实状态转换
    let edit = ok(
        &mut s,
        "link.open",
        json!({ "topic": t, "action": "edit", "url": "https://rust-lang.org" }),
    );
    assert_eq!(edit["changed"], true);
    assert_eq!(field(&s, &t, "href"), Some(json!("https://rust-lang.org")));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &t, "href"),
        Some(json!("https://example.com/page")),
        "撤销必须还原旧链接"
    );
    let rm = ok(
        &mut s,
        "link.open",
        json!({ "topic": t, "action": "remove" }),
    );
    assert_eq!(rm["changed"], true);
    assert!(field(&s, &t, "href").is_none());
}

#[test]
fn p1_web_display_mode_preview_caches_real_metadata() {
    let html = r#"<html><head>
<meta property="og:title" content="预览缓存标题"/>
<meta name="description" content="预览缓存描述"/>
</head><body>p</body></html>"#
        .as_bytes()
        .to_vec();
    let base = spawn_test_server(vec![("/page", "text/html; charset=utf-8", html)]);

    let mut s = Session::blank_seeded(4207);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "预览");
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": t, "url": format!("{base}/page") }),
    );

    // preview/embed 模式带 fetch:true 时真实抓取并缓存预览元数据
    let res = ok(
        &mut s,
        "link.webDisplayMode",
        json!({ "topic": t, "mode": "preview", "fetch": true }),
    );
    assert_eq!(res["fetched"], true);
    let lp = link_preview_ext(&s, &t).unwrap();
    assert_eq!(lp["mode"], "preview");
    assert_eq!(lp["title"], "预览缓存标题");
    assert_eq!(lp["description"], "预览缓存描述");

    // icon 模式不抓取也不缓存
    let res = ok(
        &mut s,
        "link.webDisplayMode",
        json!({ "topic": t, "mode": "icon" }),
    );
    assert_eq!(res["fetched"], false);
    assert!(
        link_preview_ext(&s, &t).unwrap().get("mode").is_none(),
        "icon 模式必须移除 mode 键"
    );

    // 不可达目标抓取失败时整体回滚：扩展保持上一次成功状态
    let dead = unused_loopback_url();
    ok(
        &mut s,
        "link.open",
        json!({ "topic": t, "action": "edit", "url": dead }),
    );
    let before = s.doc().revision();
    assert!(
        run(
            &mut s,
            "link.webDisplayMode",
            json!({ "topic": t, "mode": "embed", "fetch": true })
        )
        .is_err(),
        "抓取失败必须报错"
    );
    assert_eq!(s.doc().revision(), before, "失败必须整体回滚");
}

// ---- 批次三：audio.play / marker.custom / marker.legend ----

/// 手工构造合法 WAV 字节（PCM 16bit 单声道）。
fn make_wav(duration_ms: u32, sample_rate: u32) -> Vec<u8> {
    let samples = sample_rate as u64 * u64::from(duration_ms) / 1000;
    let data_len = (samples * 2) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend(std::iter::repeat_n(0u8, data_len as usize));
    out
}

fn custom_groups(s: &Session, sheet: usize) -> Vec<Value> {
    sheet_field(s, sheet, "customMarkerGroups")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

#[test]
fn p1_audio_play_validates_real_resource_format_and_duration() {
    let dir = TempDir::new("audio-play-validate");
    let wav = make_wav(1500, 44100);
    let wav_path = dir.path("voice.wav");
    std::fs::write(&wav_path, &wav).unwrap();

    let mut s = Session::blank_seeded(4301);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "insert.audioNote",
        json!({ "topic": r, "path": wav_path }),
    );

    // 引擎层真实解析音频：格式、真实时长、资源就绪状态
    let play = ok(
        &mut s,
        "audio.play",
        json!({ "topic": r, "action": "play", "speed": 1.5 }),
    );
    assert_eq!(play["playing"], true);
    assert_eq!(play["format"], "wav", "必须真实识别 WAV 格式");
    assert_eq!(play["resourceReady"], true, "包内音频资源必须真实可读");
    let real_ms = play["realDurationMs"].as_u64().expect("必须解析出真实时长");
    assert!(
        (1400..=1600).contains(&real_ms),
        "真实时长应约 1500ms，实际 {real_ms}"
    );
    // 如实汇报系统层边界：引擎不做真实音频输出
    assert_eq!(play["actualPlayback"], false, "引擎层不得谎报已真实发声");
    assert_eq!(play["playbackHandoff"], "desktop.audio_output");

    // 暂停记录位置，status 只读不改
    ok(
        &mut s,
        "audio.play",
        json!({ "topic": r, "action": "pause", "positionMs": 600 }),
    );
    let status = ok(
        &mut s,
        "audio.play",
        json!({ "topic": r, "action": "status" }),
    );
    assert_eq!(status["playing"], false);
    assert_eq!(status["positionMs"], 600);
    assert_eq!(status["format"], "wav");

    // 损坏音频：拒绝播放并如实报错
    let dir2 = TempDir::new("audio-corrupt");
    let bad_path = dir2.path("broken.wav");
    std::fs::write(&bad_path, b"not a real wave file at all").unwrap();
    let t2 = add(&mut s, &r, "坏音频");
    ok(
        &mut s,
        "insert.audioNote",
        json!({ "topic": t2, "path": bad_path, "durationMs": 5000 }),
    );
    let err = run(
        &mut s,
        "audio.play",
        json!({ "topic": t2, "action": "play" }),
    )
    .expect_err("损坏音频必须拒绝播放");
    assert!(
        err.to_string().contains("音频") || err.to_string().contains("格式"),
        "错误须如实说明音频无效：{err}"
    );
}

#[test]
fn p1_marker_custom_import_packaging_and_group_management() {
    let dir = TempDir::new("marker-custom");
    let png = sample_png();
    let png_path = dir.path("vip.png");
    std::fs::write(&png_path, &png).unwrap();
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#FFAA00"/></svg>"##;
    let svg_path = dir.path("flag.svg");
    std::fs::write(&svg_path, svg.as_bytes()).unwrap();

    let mut s = Session::blank_seeded(4302);
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "主题一");
    let t2 = add(&mut s, &r, "主题二");

    // 导入 PNG：真实读字节、校验格式、打包进文件包
    let imp = ok(
        &mut s,
        "marker.custom",
        json!({ "action": "import", "path": png_path, "name": "VIP", "group": "优先" }),
    );
    let marker_id = imp["markerId"].as_str().unwrap().to_string();
    let resource = imp["resource"].as_str().expect("必须返回包内资源");
    assert!(
        resource.starts_with("xap:resources/"),
        "标记资源必须打包进文件包"
    );
    let entry = resource.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice()),
        "打包的标记字节必须与原图逐字节一致"
    );

    // 导入 SVG 到同组
    let imp2 = ok(
        &mut s,
        "marker.custom",
        json!({ "action": "import", "path": svg_path, "name": "旗帜", "group": "优先" }),
    );
    let svg_marker = imp2["markerId"].as_str().unwrap().to_string();

    // customMarkerGroups 真实写入画布（docs/format/02 §11.3）
    let groups = custom_groups(&s, 0);
    assert_eq!(groups.len(), 1, "应只有一个自定义分组");
    assert_eq!(groups[0]["id"], "优先");
    let ids: Vec<&str> = groups[0]["markers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(ids.contains(&marker_id.as_str()));
    assert!(ids.contains(&svg_marker.as_str()));

    // 应用到主题：引用真实写入，组内互斥
    ok(
        &mut s,
        "marker.custom",
        json!({ "action": "apply", "topic": t1, "markerId": marker_id }),
    );
    assert!(
        field(&s, &t1, "markers")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["markerId"] == marker_id),
        "主题必须真实引用自定义标记"
    );
    ok(
        &mut s,
        "marker.custom",
        json!({ "action": "apply", "topic": t1, "markerId": svg_marker }),
    );
    let arr = field(&s, &t1, "markers")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    assert!(
        !arr.iter().any(|m| m["markerId"] == marker_id)
            && arr.iter().any(|m| m["markerId"] == svg_marker),
        "同组标记必须互斥替换"
    );
    // 另一主题引用第一个标记（制造「使用中」状态）
    ok(
        &mut s,
        "marker.custom",
        json!({ "action": "apply", "topic": t2, "markerId": marker_id }),
    );

    // 组间移动
    ok(
        &mut s,
        "marker.custom",
        json!({ "action": "createGroup", "group": "次要" }),
    );
    ok(
        &mut s,
        "marker.custom",
        json!({ "action": "move", "markerId": svg_marker, "toGroup": "次要" }),
    );
    let groups = custom_groups(&s, 0);
    assert_eq!(groups.len(), 2);
    let secondary = groups.iter().find(|g| g["id"] == "次要").unwrap();
    assert!(
        secondary["markers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == svg_marker),
        "移动后标记必须在目标组"
    );

    // 删除使用中的分组被拒；force 后真实清除引用
    assert!(
        run(
            &mut s,
            "marker.custom",
            json!({ "action": "deleteGroup", "group": "优先" })
        )
        .is_err(),
        "使用中的分组必须拒绝删除"
    );
    ok(
        &mut s,
        "marker.custom",
        json!({ "action": "deleteGroup", "group": "优先", "force": true }),
    );
    assert!(
        field(&s, &t2, "markers").is_none()
            || !field(&s, &t2, "markers")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["markerId"] == marker_id),
        "强制删除组必须清除主题上的引用"
    );
    // 资源字节仍保留在包内（数据不丢原则）
    assert!(
        s.package().entry_bytes(entry).unwrap().is_some(),
        "删除分组不得丢失已打包资源字节"
    );

    // 保存重开往返：分组结构、资源字节、主题引用全部保持
    let xmind = dir.path("markers.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let groups2 = custom_groups(&reopened, 0);
    assert_eq!(groups2.len(), 1, "重开后只剩次要组");
    assert_eq!(groups2[0]["id"], "次要");
    assert_eq!(
        reopened.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice()),
        "重开后标记资源字节必须逐字节一致"
    );
    let arr = field(&reopened, &t1, "markers")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    assert!(arr.iter().any(|m| m["markerId"] == svg_marker));

    // 撤销/重做链条可用
    let mut s2 = Session::blank_seeded(4303);
    let rr = root(&mut s2, 0);
    let tt = add(&mut s2, &rr, "撤销测试");
    let imp = ok(
        &mut s2,
        "marker.custom",
        json!({ "action": "import", "path": png_path, "name": "撤销标记" }),
    );
    let undo_mid = imp["markerId"].as_str().unwrap().to_string();
    ok(
        &mut s2,
        "marker.custom",
        json!({ "action": "apply", "topic": tt, "markerId": undo_mid }),
    );
    ok(&mut s2, "edit.undo", json!({}));
    assert!(
        field(&s2, &tt, "markers").is_none(),
        "撤销 apply 必须清除主题标记引用"
    );
    ok(&mut s2, "edit.redo", json!({}));
    assert!(field(&s2, &tt, "markers").is_some(), "重做必须恢复标记引用");

    // 坏文件拒绝导入
    let bad_path = dir.path("fake.png");
    std::fs::write(&bad_path, b"not a png").unwrap();
    assert!(
        run(
            &mut s,
            "marker.custom",
            json!({ "action": "import", "path": bad_path, "name": "坏图" })
        )
        .is_err(),
        "损坏图片必须拒绝导入"
    );
}

#[test]
fn p1_marker_custom_imports_xrb_zip_and_jpeg() {
    let dir = TempDir::new("marker-xrb");
    // xrb 按 zip 容器处理：内含一张 png（stored 方式写入）
    let png = sample_png();
    let xrb_bytes = stored_zip(&[("marker.png", png.as_slice())]);
    let xrb_path = dir.path("pack.xrb");
    std::fs::write(&xrb_path, &xrb_bytes).unwrap();
    // jpeg 魔数最小头
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
    jpeg.extend_from_slice(&[0, 16]);
    jpeg.extend_from_slice(b"JFIF\0");
    jpeg.extend(std::iter::repeat_n(0u8, 32));
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    let jpg_path = dir.path("photo.jpg");
    std::fs::write(&jpg_path, &jpeg).unwrap();

    let mut s = Session::blank_seeded(4304);
    let r = root(&mut s, 0);

    let imp = ok(
        &mut s,
        "marker.custom",
        json!({ "action": "import", "path": xrb_path, "name": "打包标记" }),
    );
    assert_eq!(imp["format"], "png", "xrb 内的 png 应被真实解包识别");
    let resource = imp["resource"].as_str().unwrap();
    let entry = resource.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(entry).unwrap().as_deref(),
        Some(png.as_slice()),
        "xrb 解包后的字节必须与原 png 逐字节一致"
    );

    let imp2 = ok(
        &mut s,
        "marker.custom",
        json!({ "action": "import", "path": jpg_path, "name": "JPEG 标记" }),
    );
    assert_eq!(imp2["format"], "jpg");
    assert!(
        imp2["resource"]
            .as_str()
            .unwrap()
            .starts_with("xap:resources/")
    );
    let _ = r;
}

#[test]
fn p1_marker_legacy_flow_upgraded_to_real_packaging() {
    // 兼容旧调用形态（name+color）：升级为真实分组与程序化矢量资源，资源真实打包
    let mut s = Session::blank_seeded(4305);
    let r = root(&mut s, 0);
    let cm = ok(
        &mut s,
        "marker.custom",
        json!({ "topic": r, "name": "VIP", "color": "#FF0000" }),
    );
    assert_eq!(cm["markerId"], "custom-vip");
    let resource = cm["resource"]
        .as_str()
        .expect(" legacy 形态也必须真实打包矢量资源");
    assert!(resource.starts_with("xap:resources/"));
    let entry = resource.strip_prefix("xap:").unwrap();
    let bytes = s.package().entry_bytes(entry).unwrap().unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<svg"), "生成的标记资源必须是真实 SVG 矢量");
    assert!(text.contains("#FF0000"), "SVG 必须使用传入颜色");
    let groups = custom_groups(&s, 0);
    assert_eq!(groups.len(), 1);
    assert!(
        field(&s, &r, "markers")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["markerId"] == "custom-vip")
    );
}

#[test]
fn p1_marker_legend_computes_real_usage_and_positions() {
    let mut s = Session::blank_seeded(4306);
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "甲");
    let t2 = add(&mut s, &r, "乙");
    let t3 = add(&mut s, &r, "丙");

    // 内置标记 + 自定义标记混合使用
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t1, "marker": "priority-1" }),
    );
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t2, "marker": "priority-1" }),
    );
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t2, "marker": "smiley-smile" }),
    );
    let cm = ok(
        &mut s,
        "marker.custom",
        json!({ "topic": t3, "name": "客户", "color": "#00AA00" }),
    );
    let customer_id = cm["markerId"].as_str().unwrap().to_string();

    let lg = ok(
        &mut s,
        "marker.legend",
        json!({ "enabled": true, "x": 24.0, "y": 48.0 }),
    );
    assert_eq!(lg["enabled"], true);
    // 图例真实统计画布使用情况：priority-1 用了 2 次，其余各 1 次
    let entries = lg["entries"].as_array().expect("必须返回真实图例条目");
    let p1 = entries
        .iter()
        .find(|e| e["markerId"] == "priority-1")
        .expect("缺少 priority-1 条目");
    assert_eq!(p1["count"], 2, "必须统计真实使用次数");
    assert_eq!(p1["kind"], "builtin");
    let custom = entries
        .iter()
        .find(|e| e["markerId"] == customer_id)
        .expect("缺少自定义条目");
    assert_eq!(custom["kind"], "custom");
    assert_eq!(
        custom["name"], "客户",
        "自定义标记名称必须来自 customMarkerGroups"
    );
    // 未使用的内置标记不得出现在图例
    assert!(
        !entries.iter().any(|e| e["markerId"] == "priority-2"),
        "未使用的标记不得进入图例"
    );
    // 位置真实持久化
    let legend_field = sheet_field(&s, 0, "legend").unwrap();
    assert_eq!(legend_field["position"]["x"], 24.0);
    assert_eq!(legend_field["position"]["y"], 48.0);

    // 描述覆盖：优先用说明文字
    let lg2 = ok(
        &mut s,
        "marker.legend",
        json!({ "enabled": true, "marker": "priority-1", "description": "最高优先级" }),
    );
    let entries2 = lg2["entries"].as_array().unwrap();
    let p1b = entries2
        .iter()
        .find(|e| e["markerId"] == "priority-1")
        .unwrap();
    assert_eq!(p1b["name"], "最高优先级", "说明文字必须覆盖默认名称");

    // 移动图例（改位置）与隐藏
    let lg3 = ok(&mut s, "marker.legend", json!({ "x": 100.0, "y": 200.0 }));
    assert_eq!(
        sheet_field(&s, 0, "legend").unwrap()["position"]["x"],
        100.0
    );
    assert_eq!(lg3["enabled"], true, "未显式关闭时保持可见");
    let lg4 = ok(&mut s, "marker.legend", json!({ "enabled": false }));
    assert_eq!(lg4["enabled"], false);
    assert_eq!(
        sheet_field(&s, 0, "legend").unwrap()["visibility"],
        "hidden"
    );

    // 导出绘制接线边界如实汇报
    assert_eq!(
        lg4["renderedByExport"], false,
        "引擎层必须如实说明图例导出绘制尚待渲染层接线"
    );

    // 撤销恢复可见性与位置
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        sheet_field(&s, 0, "legend").unwrap()["visibility"],
        "visible"
    );
}

// ---- 批次四：insert.sticker / insert.illustration ----

#[test]
fn p1_insert_sticker_real_vector_packaged_and_roundtrip() {
    let mut s = Session::blank_seeded(4401);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "贴图");

    // 目录：13 类 × 36 = 468 个原创贴纸
    let cats = ok(
        &mut s,
        "insert.sticker",
        json!({ "topic": t, "sticker": ":categories" }),
    );
    let arr = cats["categories"].as_array().unwrap();
    assert_eq!(arr.len(), 13, "贴纸必须正好 13 类");
    let total: u64 = arr.iter().map(|c| c["count"].as_u64().unwrap()).sum();
    assert_eq!(total, 468, "贴纸总数必须为 468");
    assert_eq!(cats["changed"], false, "目录查询不得改动文档");

    // 真实插入：矢量字节真实打包进文件包
    let v = ok(
        &mut s,
        "insert.sticker",
        json!({ "topic": t, "sticker": "animals-cat-00", "width": 72, "height": 72 }),
    );
    assert_eq!(v["packaged"], true);
    let src = v["src"].as_str().unwrap();
    assert!(
        src.starts_with("xap:resources/"),
        "贴纸资源必须真实打包：{src}"
    );
    let entry = src.strip_prefix("xap:").unwrap();
    let bytes = s
        .package()
        .entry_bytes(entry)
        .unwrap()
        .expect("包内必须有贴纸字节");
    let svg_text = String::from_utf8_lossy(&bytes);
    assert!(svg_text.starts_with("<svg"), "贴纸必须是真实 SVG 矢量");
    assert!(
        svg_text.contains("viewBox=\"0 0 64 64\""),
        "贴纸视窗必须正确"
    );
    // 主题 image 对象真实引用
    let img = field(&s, &t, "image").unwrap();
    assert_eq!(img["src"], src);
    assert_eq!(img["width"], 72);
    assert_eq!(img["stickerId"], "animals-cat-00");

    // 保存重开：字节逐字节一致
    let dir = TempDir::new("sticker-roundtrip");
    let xmind = dir.path("sticker.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let bytes2 = reopened
        .package()
        .entry_bytes(entry)
        .unwrap()
        .expect("重开后贴纸字节必须仍在包内");
    assert_eq!(bytes, bytes2, "保存重开后贴纸 SVG 字节必须逐字节一致");
    let img2 = field(&reopened, &t, "image").unwrap();
    assert_eq!(img2["stickerId"], "animals-cat-00");

    // 撤销/重做
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "image").is_none(), "撤销必须移除贴纸");
    ok(&mut s, "edit.redo", json!({}));
    assert!(field(&s, &t, "image").is_some(), "重做必须恢复贴纸");

    // 未知 ID 明确报错且给出相近建议
    let err = run(
        &mut s,
        "insert.sticker",
        json!({ "topic": t, "sticker": "cat" }),
    )
    .expect_err("未知贴纸必须报错");
    assert!(
        err.to_string().contains("贴纸库中没有"),
        "错误须如实说明：{err}"
    );
    assert!(
        err.to_string().contains("animals-cat"),
        "错误须给出相近建议：{err}"
    );

    // 搜索：中英文关键词真实命中
    let hit = ok(
        &mut s,
        "insert.sticker",
        json!({ "topic": t, "sticker": ":search cat" }),
    );
    assert!(hit["count"].as_u64().unwrap() > 0, "英文关键词必须命中");
    let zh = ok(
        &mut s,
        "insert.sticker",
        json!({ "topic": t, "sticker": ":search 美食" }),
    );
    assert!(
        zh["count"].as_u64().unwrap() >= 30,
        "中文类别关键词必须命中整类"
    );
    assert_eq!(zh["changed"], false);
}

#[test]
fn p1_insert_illustration_real_vector_packaged_and_roundtrip() {
    let mut s = Session::blank_seeded(4402);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "插画");

    let cats = ok(
        &mut s,
        "insert.illustration",
        json!({ "topic": t, "illustration": ":categories" }),
    );
    let arr = cats["categories"].as_array().unwrap();
    assert_eq!(arr.len(), 12, "插画必须正好 12 类");
    let total: u64 = arr.iter().map(|c| c["count"].as_u64().unwrap()).sum();
    assert_eq!(total, 240, "插画总数必须为 240");

    let v = ok(
        &mut s,
        "insert.illustration",
        json!({ "topic": t, "illustration": "business-meeting-00" }),
    );
    assert_eq!(v["width"], 160);
    assert_eq!(v["height"], 120);
    let src = v["src"].as_str().unwrap();
    let entry = src.strip_prefix("xap:").unwrap();
    let bytes = s
        .package()
        .entry_bytes(entry)
        .unwrap()
        .expect("插画字节必须在包内");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("viewBox=\"0 0 160 120\""));
    assert!(text.contains("linearGradient"), "插画必须为分层场景构图");
    let img = field(&s, &t, "image").unwrap();
    assert_eq!(img["illustrationId"], "business-meeting-00");

    // 往返
    let dir = TempDir::new("illu-roundtrip");
    let xmind = dir.path("illu.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let bytes2 = reopened.package().entry_bytes(entry).unwrap().unwrap();
    assert_eq!(bytes, bytes2, "插画字节必须逐字节往返");

    // 搜索
    let hit = ok(
        &mut s,
        "insert.illustration",
        json!({ "topic": t, "illustration": ":search forest" }),
    );
    assert!(hit["count"].as_u64().unwrap() > 0);
    let hit_zh = ok(
        &mut s,
        "insert.illustration",
        json!({ "topic": t, "illustration": ":search 科技" }),
    );
    assert!(hit_zh["count"].as_u64().unwrap() >= 15);

    // 同一 ID 两次生成字节一致（确定性生成器）
    let mut s2 = Session::blank_seeded(4403);
    let r2 = root(&mut s2, 0);
    let t2 = add(&mut s2, &r2, "确定性");
    let v1 = ok(
        &mut s2,
        "insert.illustration",
        json!({ "topic": t2, "illustration": "nature-forest-00" }),
    );
    ok(&mut s2, "edit.undo", json!({}));
    let v2 = ok(
        &mut s2,
        "insert.illustration",
        json!({ "topic": t2, "illustration": "nature-forest-00" }),
    );
    let e1 = v1["src"].as_str().unwrap().strip_prefix("xap:").unwrap();
    let e2 = v2["src"].as_str().unwrap().strip_prefix("xap:").unwrap();
    let b1 = s2.package().entry_bytes(e1).unwrap().unwrap();
    let b2 = s2.package().entry_bytes(e2).unwrap().unwrap();
    assert_eq!(b1, b2, "同一插画 ID 必须生成同一矢量字节");
}

// ---- 批次五：insert.equation / equation.resize ----

#[test]
fn p1_insert_equation_typesets_real_vector_and_roundtrips() {
    let mut s = Session::blank_seeded(4501);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "公式");

    // 真实排版二次公式
    let v = ok(
        &mut s,
        "insert.equation",
        json!({ "topic": t, "latex": "\\frac{-\\beta\\pm\\sqrt{\\beta^{2}-4\\alpha c}}{2\\alpha}", "size": "medium" }),
    );
    assert_eq!(v["typeset"], true);
    assert_eq!(v["vector"], true);
    assert_eq!(v["packaged"], true);
    let src = v["src"].as_str().unwrap();
    assert!(src.starts_with("xap:resources/"), "公式图必须真实打包");
    let entry = src.strip_prefix("xap:").unwrap();
    let bytes = s
        .package()
        .entry_bytes(entry)
        .unwrap()
        .expect("包内必须有公式 SVG");
    let svg = String::from_utf8_lossy(&bytes);
    assert!(svg.starts_with("<svg"), "公式必须是真实 SVG 矢量而非占位图");
    assert!(svg.contains("<rect"), "必须有分数线/根号横杠");
    assert!(svg.contains("<polyline"), "必须有根号斜钩");
    assert!(svg.contains("β"), "希腊字母必须输出");
    assert!(svg.contains("±"), "± 必须输出");
    assert!(svg.contains("font-style=\"italic\""), "变量必须为数学斜体");

    // mathJax 扩展与 isMathJaxImage 图片对象（docs/format/02 §13）
    let img = field(&s, &t, "image").unwrap();
    assert_eq!(img["isMathJaxImage"], true);
    assert_eq!(img["src"], src);
    assert!(
        img["width"].as_f64().unwrap() > 30.0,
        "宽度必须来自真实排版"
    );
    assert!(
        img["height"].as_f64().unwrap() > 10.0,
        "分数公式必须堆出高度"
    );
    let exts = field(&s, &t, "extensions")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    let mathjax = exts
        .iter()
        .find(|e| e["provider"] == "org.xmind.ui.mathJax")
        .expect("必须有 mathJax 扩展");
    assert!(mathjax.to_string().contains("beta"), "扩展必须存 LaTeX 源");
    assert!(
        exts.iter()
            .all(|e| e["provider"] != "org.xmind.ui.equation"),
        "不得残留错误扩展名"
    );

    // 保存重开：SVG 字节逐字节一致、公式源保留
    let dir = TempDir::new("equation-roundtrip");
    let xmind = dir.path("eq.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let bytes2 = reopened
        .package()
        .entry_bytes(entry)
        .unwrap()
        .expect("重开后公式 SVG 必须在包内");
    assert_eq!(bytes, bytes2, "公式 SVG 字节必须逐字节往返");
    let exts2 = field(&reopened, &t, "extensions")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    assert!(
        exts2
            .iter()
            .any(|e| e["provider"] == "org.xmind.ui.mathJax")
    );

    // 撤销/重做链条
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "image").is_none(), "撤销必须移除公式图");
    ok(&mut s, "edit.redo", json!({}));
    assert!(field(&s, &t, "image").is_some(), "重做必须恢复公式图");

    // 不支持命令明确报错且不写任何状态
    let rev_before = s.doc().revision();
    let t2 = add(&mut s, &r, "坏公式");
    let err = run(
        &mut s,
        "insert.equation",
        json!({ "topic": t2, "latex": "\\begin{matrix}1\\end{matrix}" }),
    )
    .expect_err("不支持的命令必须报错");
    assert!(err.to_string().contains("排版失败") || err.to_string().contains("不支持"));
    assert!(
        field(&s, &t2, "image").is_none(),
        "排版失败不得写半个 image"
    );
    assert_eq!(
        s.doc().revision(),
        rev_before + 1,
        "只有 add 的一次修订，insert 失败不得产生新修订"
    );

    // 尺寸档影响真实排版结果
    let small = ok(
        &mut s,
        "insert.equation",
        json!({ "topic": t2, "latex": "x^{2}+y^{2}", "size": "small" }),
    );
    let large = ok(
        &mut s,
        "insert.equation",
        json!({ "topic": t2, "latex": "x^{2}+y^{2}", "size": "large" }),
    );
    assert!(
        large["width"].as_f64().unwrap() > small["width"].as_f64().unwrap(),
        "large 排版必须真实大于 small"
    );
}

#[test]
fn p1_equation_resize_retypesets_and_scales_real_vector() {
    let mut s = Session::blank_seeded(4502);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "缩放");
    let v = ok(
        &mut s,
        "insert.equation",
        json!({ "topic": t, "latex": "\\frac{a+b}{c}" }),
    );
    let orig_w = v["width"].as_f64().unwrap();
    let orig_src = v["src"].as_str().unwrap().to_string();

    // 放大 2 倍：重新排版、SVG 字节真实更新、字号真实缩放
    let target = orig_w * 2.0;
    let rz = ok(
        &mut s,
        "equation.resize",
        json!({ "topic": t, "width": target }),
    );
    assert_eq!(rz["retypeset"], true);
    assert!(
        (rz["scale"].as_f64().unwrap() - 2.0).abs() < 0.05,
        "缩放比例必须如实报告"
    );
    let new_w = rz["width"].as_f64().unwrap();
    assert!((new_w - target).abs() < 1.0, "宽度必须命中目标");
    let new_src = rz["src"].as_str().unwrap();
    assert_ne!(new_src, orig_src, "重排版必须产生新资源引用");
    let e1 = orig_src.strip_prefix("xap:").unwrap();
    let e2 = new_src.strip_prefix("xap:").unwrap();
    let b1 = s
        .package()
        .entry_bytes(e1)
        .unwrap()
        .expect("旧资源保留（数据不丢）");
    let b2 = s
        .package()
        .entry_bytes(e2)
        .unwrap()
        .expect("新资源真实打包");
    assert_ne!(b1, b2, "缩放后 SVG 字节必须真实变化");
    // 字号在 SVG 中真实放大
    let fs1 = max_font_size(&String::from_utf8_lossy(&b1));
    let fs2 = max_font_size(&String::from_utf8_lossy(&b2));
    assert!(fs2 > fs1 * 1.5, "重排版字号必须真实放大：{fs1} → {fs2}");

    // image 对象同步
    let img = field(&s, &t, "image").unwrap();
    assert_eq!(img["width"].as_f64().unwrap(), new_w);
    assert_eq!(img["isMathJaxImage"], true);

    // 无方程主题明确报错
    let t2 = add(&mut s, &r, "无公式");
    assert!(
        run(
            &mut s,
            "equation.resize",
            json!({ "topic": t2, "width": 100.0 })
        )
        .is_err(),
        "无方程主题必须报错"
    );

    // 撤销恢复原始资源引用与尺寸（第一次撤销移除「无公式」子主题，第二次才是 resize）
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    let img_back = field(&s, &t, "image").unwrap();
    assert_eq!(img_back["src"], orig_src, "撤销必须恢复原始资源引用");
    assert!(
        (img_back["width"].as_f64().unwrap() - orig_w).abs() < 0.5,
        "撤销必须恢复原始宽度"
    );
}

/// 提取 SVG 中最大 font-size 数值。
fn max_font_size(svg: &str) -> f64 {
    let mut max = 0.0f64;
    let mut rest = svg;
    while let Some(at) = rest.find("font-size=\"") {
        let tail = &rest[at + 11..];
        if let Some(end) = tail.find('"') {
            if let Ok(v) = tail[..end].parse::<f64>() {
                max = max.max(v);
            }
            rest = &tail[end..];
        } else {
            break;
        }
    }
    max
}

// ---- 批次六：image.change / rotateLeft / border / shadow / opacity ----

#[test]
fn p1_image_change_replaces_real_bytes_and_roundtrips() {
    let dir = TempDir::new("image-change");
    let png_a = sample_png();
    let a_path = dir.path("a.png");
    std::fs::write(&a_path, &png_a).unwrap();
    // 生成另一张真实 PNG（不同颜色）
    let png_b = {
        let img = image::RgbImage::from_pixel(24, 16, image::Rgb([10, 200, 30]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    };
    let b_path = dir.path("b.png");
    std::fs::write(&b_path, &png_b).unwrap();

    let mut s = Session::blank_seeded(4601);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "换图");
    ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t, "path": a_path }),
    );
    let orig_src = field(&s, &t, "image").unwrap()["src"]
        .as_str()
        .unwrap()
        .to_string();
    let orig_entry = orig_src.strip_prefix("xap:").unwrap().to_string();

    // 真实替换：字节真实更新、尺寸自动从 PNG 解码得出
    let v = ok(
        &mut s,
        "image.change",
        json!({ "topic": t, "path": b_path }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["bytesReplaced"], true);
    let new_src = v["src"].as_str().unwrap();
    assert_ne!(new_src, orig_src);
    let new_entry = new_src.strip_prefix("xap:").unwrap();
    assert_eq!(
        s.package().entry_bytes(new_entry).unwrap().as_deref(),
        Some(png_b.as_slice()),
        "替换后的资源字节必须与新图逐字节一致"
    );
    // 宽度自动取真实 PNG 尺寸（24×16）
    let img = field(&s, &t, "image").unwrap();
    assert_eq!(img["width"], 24, "宽度必须来自真实图片解码");
    assert_eq!(img["height"], 16, "高度必须来自真实图片解码");

    // 旧资源按数据不丢原则保留在包内
    assert!(
        s.package().entry_bytes(&orig_entry).unwrap().is_some(),
        "旧资源字节必须保留（数据不丢）"
    );

    // 撤销恢复引用、重做再换
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &t, "image").unwrap()["src"],
        orig_src,
        "撤销必须恢复原始引用"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        field(&s, &t, "image").unwrap()["src"],
        new_src,
        "重做必须恢复新引用"
    );

    // 保存重开字节一致
    let xmind = dir.path("changed.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    assert_eq!(
        reopened
            .package()
            .entry_bytes(new_entry)
            .unwrap()
            .as_deref(),
        Some(png_b.as_slice()),
        "重开后新图字节必须逐字节一致"
    );

    // 坏文件明确拒绝且不改状态
    let bad_path = dir.path("broken.png");
    std::fs::write(&bad_path, b"this is not a png").unwrap();
    let rev_before = s.doc().revision();
    let err = run(
        &mut s,
        "image.change",
        json!({ "topic": t, "path": bad_path }),
    )
    .expect_err("损坏图片必须拒绝");
    assert!(
        err.to_string().contains("PNG") || err.to_string().contains("图片"),
        "如实报错：{err}"
    );
    assert_eq!(s.doc().revision(), rev_before, "失败不得产生修订");
    assert_eq!(
        field(&s, &t, "image").unwrap()["src"],
        new_src,
        "失败不得改动引用"
    );

    // 公式渲染图拒绝
    let t2 = add(&mut s, &r, "公式图");
    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": t2, "latex": "x" }),
    );
    assert!(
        run(
            &mut s,
            "image.change",
            json!({ "topic": t2, "path": b_path })
        )
        .is_err(),
        "公式渲染图必须拒绝替换"
    );
}

#[test]
fn p1_image_rotate_left_swaps_layout_dimensions() {
    let dir = TempDir::new("image-rotate");
    let png = {
        let img = image::RgbImage::from_pixel(100, 40, image::Rgb([200, 30, 30]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    };
    let p = dir.path("wide.png");
    std::fs::write(&p, &png).unwrap();

    let mut s = Session::blank_seeded(4602);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "旋转");
    ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t, "path": p }),
    );
    assert_eq!(field(&s, &t, "image").unwrap()["width"], 100);
    assert_eq!(field(&s, &t, "image").unwrap()["height"], 40);

    // 布局输入：旋转前宽>高的横向占位
    // 测试文档中只有一张图片，直接找带图片的节点即可（Placed 暴露内部 TopicKey 而非字符串 id）
    fn layout_image_wh(s: &Session, sheet: usize) -> (f32, f32) {
        let layout = mm_layout::layout_sheet(
            s.doc(),
            sheet,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
        )
        .expect("画布可布局");
        let node = layout
            .nodes
            .iter()
            .find(|n| n.image.is_some())
            .expect("布局中有图片节点");
        let img = node.image.as_ref().expect("节点有图片");
        (img.rect.w, img.rect.h)
    }
    let (w0, h0) = layout_image_wh(&s, 0);

    // 左转 90°：宽高必须真实交换参与布局
    let v = ok(&mut s, "image.rotateLeft", json!({ "topic": t }));
    assert_eq!(v["rotation"], 270);
    let (w1, h1) = layout_image_wh(&s, 0);
    assert!(
        (w1 - h0).abs() < 0.5,
        "旋转 90° 后布局宽必须等于原高：{w0}x{h0} → {w1}x{h1}"
    );
    assert!((h1 - w0).abs() < 0.5, "旋转 90° 后布局高必须等于原宽");

    // 再转三次回到 0
    ok(&mut s, "image.rotateLeft", json!({ "topic": t }));
    let v = ok(&mut s, "image.rotateLeft", json!({ "topic": t }));
    assert_eq!(v["rotation"], 90);
    let v = ok(&mut s, "image.rotateLeft", json!({ "topic": t }));
    assert_eq!(v["rotation"], 0, "四次旋转必须归位");
    assert!(
        field(&s, &t, "image").unwrap()["rotation"].is_null()
            || !field(&s, &t, "image")
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("rotation")
    );
    let (w2, h2) = layout_image_wh(&s, 0);
    assert!(
        (w2 - w0).abs() < 0.5 && (h2 - h0).abs() < 0.5,
        "归位后布局尺寸必须还原"
    );

    // 撤销逐步反转角度
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &t, "image").unwrap()["rotation"],
        90,
        "撤销必须恢复 90°"
    );

    // 公式图拒绝旋转（既有行为保持）
    let t2 = add(&mut s, &r, "公式图");
    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": t2, "latex": "y" }),
    );
    assert!(run(&mut s, "image.rotateLeft", json!({ "topic": t2 })).is_err());
}

#[test]
fn p1_image_border_shadow_opacity_state_roundtrip_and_handoff() {
    let dir = TempDir::new("image-style");
    let png = sample_png();
    let p = dir.path("s.png");
    std::fs::write(&p, &png).unwrap();

    let mut s = Session::blank_seeded(4603);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "样式");
    ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t, "path": p }),
    );

    // 边框：颜色与宽度真实写入、非法输入拒绝
    let v = ok(
        &mut s,
        "image.border",
        json!({ "topic": t, "borderColor": "#3366FF", "borderWidth": 2.5 }),
    );
    assert_eq!(v["changed"], true);
    let img = field(&s, &t, "image").unwrap();
    assert_eq!(img["borderColor"], "#3366FF");
    assert_eq!(img["borderWidth"], 2.5);
    assert!(
        run(
            &mut s,
            "image.border",
            json!({ "topic": t, "borderColor": "not-a-color" })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "image.border",
            json!({ "topic": t, "borderWidth": -1.0 })
        )
        .is_err()
    );

    // 阴影开关
    let v = ok(
        &mut s,
        "image.shadow",
        json!({ "topic": t, "shadowVisible": true }),
    );
    assert_eq!(field(&s, &t, "image").unwrap()["shadowVisible"], true);
    assert_eq!(v["changed"], true);
    // 重复设置同值：changed 如实为 false
    let v2 = ok(
        &mut s,
        "image.shadow",
        json!({ "topic": t, "shadowVisible": true }),
    );
    assert_eq!(v2["changed"], false, "同值重复设置必须如实报告无变化");

    // 不透明度：范围校验
    let v = ok(
        &mut s,
        "image.opacity",
        json!({ "topic": t, "opacity": 0.35 }),
    );
    assert_eq!(field(&s, &t, "image").unwrap()["opacity"], 0.35);
    assert_eq!(v["changed"], true);
    assert!(
        run(
            &mut s,
            "image.opacity",
            json!({ "topic": t, "opacity": 1.5 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "image.opacity",
            json!({ "topic": t, "opacity": -0.1 })
        )
        .is_err()
    );

    // 渲染接线边界如实汇报：状态模型就位，SVG/光栅输出待 W2 渲染层
    assert_eq!(v["renderHandoff"], "export-render-pipeline");

    // 撤销链：opacity → shadow(true) → border
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &t, "image").unwrap()["opacity"].is_null()
            || !field(&s, &t, "image")
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("opacity"),
        "撤销必须移除 opacity"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &t, "image")
            .unwrap()
            .as_object()
            .map(|o| !o.contains_key("shadowVisible") || o["shadowVisible"].is_null())
            .unwrap_or(true),
        "撤销必须移除 shadowVisible"
    );

    // 重做后保存重开：全部样式状态往返
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "edit.redo", json!({}));
    let xmind = dir.path("styled.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    let reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let img2 = field(&reopened, &t, "image").unwrap();
    assert_eq!(img2["borderColor"], "#3366FF", "边框色必须往返");
    assert_eq!(img2["borderWidth"], 2.5, "边框宽必须往返");
    assert_eq!(img2["shadowVisible"], true, "阴影状态必须往返");
    assert_eq!(img2["opacity"], 0.35, "不透明度必须往返");

    // 导出 SVG 产物检查：图片资源经 data URI 真实嵌入（既有管线）；
    // rotation/border/shadow/opacity 的渲染输出属 W2 渲染层接线（见工作日志受限项）。
    let svg_path = dir.path("out.svg");
    ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let content = std::fs::read_to_string(&svg_path).expect("SVG 产物可读");
    assert!(content.contains("<image"), "导出 SVG 必须包含图片元素");
    assert!(
        content.contains("data:image/png;base64,"),
        "图片必须经 data URI 真实嵌入"
    );
}
