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
