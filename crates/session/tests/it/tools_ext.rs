use super::*;

#[test]
fn image_change_web_video_and_outline_insert_elements() {
    let dir = TempDir::new("tools-ext-media");
    let img1 = dir.path("a.png");
    let img2 = dir.path("b.png");
    // 真实 PNG 字节（P1 #267 起 image.change 校验字节格式）
    let png_bytes = |rgb: [u8; 3]| {
        let img = image::RgbImage::from_pixel(8, 6, image::Rgb(rgb));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    };
    std::fs::write(&img1, png_bytes([200, 30, 30])).unwrap();
    std::fs::write(&img2, png_bytes([30, 30, 200])).unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "视频节点");

    ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t, "path": img1 }),
    );
    let changed = ok(
        &mut s,
        "image.change",
        json!({ "topic": t, "path": img2, "width": 300 }),
    );
    assert!(changed["src"].as_str().unwrap().contains("b.png"));
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &t, "image").unwrap()["src"]
            .as_str()
            .unwrap()
            .contains("a.png")
    );
    ok(&mut s, "edit.redo", json!({}));

    let vid = ok(
        &mut s,
        "insert.webVideo",
        json!({ "topic": t, "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "autoplay": true, "fetch": false }),
    );
    assert_eq!(vid["provider"], "youtube");
    assert_eq!(vid["autoplay"], true);
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "linkPreview").is_none());

    ok(
        &mut s,
        "outline.insertElements",
        json!({ "topic": t, "kind": "label", "value": "重点" }),
    );
    ok(
        &mut s,
        "outline.insertElements",
        json!({ "topic": t, "kind": "task" }),
    );
    assert_eq!(field(&s, &t, "labels").unwrap(), json!(["重点"]));
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "labels").is_none());
}

#[test]
fn pitch_gantt_map_shot_merge_and_masking() {
    let dir = TempDir::new("tools-ext-exports");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "联系人 alice@example.com 13812345678");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": a, "text": "演讲备注 A" }),
    );
    ok(&mut s, "insert.task", json!({ "topic": a, "progress": 60 }));

    let pv = ok(
        &mut s,
        "pitch.presenterView",
        json!({ "enabled": true, "slide": 1 }),
    );
    assert_eq!(pv["enabled"], true);
    assert_eq!(pv["current"]["note"], "演讲备注 A");

    let pre = ok(&mut s, "pitch.preview", json!({ "limit": 2 }));
    assert_eq!(pre["count"], 2);

    let vid_path = dir.path("pitch-video.json");
    let vres = ok(
        &mut s,
        "pitch.video",
        json!({ "path": vid_path, "secondsPerSlide": 5, "overwrite": true }),
    );
    assert_eq!(vres["slides"], 2);
    assert_eq!(vres["totalSeconds"], 10);
    assert!(std::path::Path::new(&vid_path).exists());

    let gantt_svg = dir.path("gantt.svg");
    let gres = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_svg, "format": "svg", "overwrite": true }),
    );
    assert_eq!(gres["tasks"], 1);
    assert!(
        std::fs::read_to_string(&gantt_svg)
            .unwrap()
            .contains("Gantt Schedule")
    );

    let shot_path = dir.path("shot.png");
    let shot = ok(
        &mut s,
        "tools.mapShot",
        json!({ "path": shot_path, "frame": "large", "aspectRatio": "16:9", "shadow": true, "overwrite": true }),
    );
    assert!(shot["width"].as_u64().unwrap() > 0);
    assert!(std::path::Path::new(&shot_path).exists());

    let extra_path = dir.path("extra.xmind");
    let mut other = Session::blank();
    let or = root(&mut other, 0);
    add(&mut other, &or, "外部子主题");
    ok(
        &mut other,
        "file.saveAs",
        json!({ "path": extra_path, "overwrite": true }),
    );

    let merged = ok(
        &mut s,
        "tools.mergeFiles",
        json!({ "paths": [extra_path], "mode": "sheets", "createToc": true }),
    );
    assert_eq!(merged["mergedFiles"], 1);
    assert_eq!(merged["totalSheets"], 3);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);

    let masked = ok(&mut s, "tools.dataMasking", json!({ "level": "sensitive" }));
    assert_eq!(masked["maskedTopics"], 1);
    assert_eq!(s.doc().sheets().len(), 2);
    let masked_tree = tree(&mut s, 1);
    assert!(masked_tree.contains("a***@example.com"));
    assert!(masked_tree.contains("*******5678"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "tools.dataMasking", json!({}))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "image.change",
            json!({ "topic": "x", "src": "a.png" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

#[test]
fn gantt_export_image_renders_real_timeline_distinct_from_mindmap() {
    let dir = TempDir::new("gantt-real-export");
    let mut s = Session::blank_seeded(2026);
    let r = root(&mut s, 0);
    let phase = add(&mut s, &r, "版本发布");
    let t1 = add(&mut s, &phase, "架构设计");
    let t2 = add(&mut s, &phase, "核心编码");

    // 2026-05-01 ~ 2026-05-04 与 2026-05-04 ~ 2026-05-09（UTC 毫秒）
    let may1: u64 = 1_777_593_600_000;
    let may4: u64 = may1 + 3 * 86_400_000;
    let may9: u64 = may1 + 8 * 86_400_000;

    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t1, "start": may1, "due": may4, "progress": 100, "status": "done" }),
    );
    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t2, "start": may4, "due": may9, "progress": 50, "status": "todo" }),
    );
    ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": t1, "to": t2, "type": "FS" }),
    );
    ok(&mut s, "gantt.summaryTask", json!({ "topic": phase }));

    // 1. 导出甘特图 SVG，验证真实日期刻度、任务条、进度与依赖连线
    let gantt_svg = dir.path("gantt.svg");
    let svg_res = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_svg, "format": "svg", "overwrite": true }),
    );
    assert_eq!(svg_res["tasks"], 3);
    let svg_text = std::fs::read_to_string(&gantt_svg).unwrap();
    assert!(
        svg_text.contains("05-01"),
        "甘特 SVG 应包含真实日期刻度 05-01"
    );
    assert!(
        svg_text.contains("05/01-05/04"),
        "甘特 SVG 应包含任务日期区间"
    );
    assert!(svg_text.contains("50%"), "甘特 SVG 应包含任务进度 50%");
    assert!(svg_text.contains("<path "), "甘特 SVG 应绘制依赖连线");
    assert!(
        svg_text.contains("<polygon "),
        "甘特 SVG 应绘制汇总任务角标与箭头"
    );

    // 2. 导出甘特图 PNG / JPEG，并与普通导图 PNG / JPEG 逐字节比较：必须真正不同且合法可解码
    let gantt_png = dir.path("gantt.png");
    let gantt_jpg = dir.path("gantt.jpg");
    let map_png = dir.path("map.png");
    let map_jpg = dir.path("map.jpg");

    let gp = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_png, "format": "png", "overwrite": true }),
    );
    let gj = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_jpg, "format": "jpeg", "overwrite": true }),
    );
    ok(
        &mut s,
        "export.png",
        json!({ "path": map_png, "overwrite": true }),
    );
    ok(
        &mut s,
        "export.jpeg",
        json!({ "path": map_jpg, "overwrite": true }),
    );

    let gantt_png_bytes = std::fs::read(&gantt_png).unwrap();
    let map_png_bytes = std::fs::read(&map_png).unwrap();
    assert_ne!(
        gantt_png_bytes, map_png_bytes,
        "甘特图 PNG 不得等于普通导图 PNG"
    );
    let dec_png = image::load_from_memory(&gantt_png_bytes).unwrap();
    assert_eq!(u64::from(dec_png.width()), gp["width"].as_u64().unwrap());
    assert_eq!(u64::from(dec_png.height()), gp["height"].as_u64().unwrap());

    let gantt_jpg_bytes = std::fs::read(&gantt_jpg).unwrap();
    let map_jpg_bytes = std::fs::read(&map_jpg).unwrap();
    assert_ne!(
        gantt_jpg_bytes, map_jpg_bytes,
        "甘特图 JPEG 不得等于普通导图 JPEG"
    );
    let dec_jpg = image::load_from_memory(&gantt_jpg_bytes).unwrap();
    assert_eq!(u64::from(dec_jpg.width()), gj["width"].as_u64().unwrap());
    assert_eq!(u64::from(dec_jpg.height()), gj["height"].as_u64().unwrap());
}

#[test]
fn merge_files_preserves_styles_resources_relationships_and_toc_links() {
    let dir = TempDir::new("merge-rich");

    // 1. 构造含样式、真实附件、真实图片与关系线的源 .xmind
    let att_file = dir.path("spec.dat");
    let att_bytes = b"MERGE_ATTACHMENT_BYTES_2026".to_vec();
    std::fs::write(&att_file, &att_bytes).unwrap();

    let img_file = dir.path("logo.png");
    let png_bytes = {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_pixel(6, 6, image::Rgba([200, 50, 80, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };
    std::fs::write(&img_file, &png_bytes).unwrap();

    let mut src = Session::blank_seeded(301);
    let sr = root(&mut src, 0);
    let n1 = add(&mut src, &sr, "带附件节点");
    let n2 = add(&mut src, &sr, "带图片节点");
    ok(
        &mut src,
        "style.fillColor",
        json!({ "topic": n1, "value": "#112233" }),
    );
    ok(
        &mut src,
        "insert.attachment",
        json!({ "topic": n1, "path": att_file }),
    );
    ok(
        &mut src,
        "insert.localImage",
        json!({ "topic": n2, "path": img_file }),
    );
    let rel_id = ok(&mut src, "rel.add", json!({ "topic": [n1, n2] }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut src,
        "rel.editTitle",
        json!({ "relationship": rel_id, "title": "依赖关系" }),
    );
    let src_xmind = dir.path("src.xmind");
    ok(&mut src, "file.saveAs", json!({ "path": src_xmind }));

    // 2. 合并到目标会话（生成目录画布），保存后删除源文件
    let mut dst = Session::blank_seeded(302);
    let merged = ok(
        &mut dst,
        "tools.mergeFiles",
        json!({ "paths": [src_xmind], "mode": "sheets", "createToc": true }),
    );
    assert_eq!(merged["migratedResources"], 2);
    assert_eq!(merged["migratedRelationships"], 1);
    assert_eq!(dst.doc().sheets().len(), 3);

    let merged_xmind = dir.path("merged.xmind");
    ok(&mut dst, "file.saveAs", json!({ "path": merged_xmind }));
    std::fs::remove_file(&src_xmind).unwrap();
    std::fs::remove_file(&att_file).unwrap();
    std::fs::remove_file(&img_file).unwrap();

    // 3. 重开合并后的文件：核对目录跳转、样式、关系线和资源逐字节无损
    let mut reopened = Session::open(PathBuf::from(&merged_xmind).as_path()).unwrap();
    // 画布 0 是目录画布，其子主题 href 应指向画布 2（合并画布）的根主题 ID
    let toc_root = reopened.doc().sheets()[0].root;
    let toc_item_key = reopened.doc().topic(toc_root).unwrap().children()[0];
    let merged_root_id = reopened
        .doc()
        .topic(reopened.doc().sheets()[2].root)
        .unwrap()
        .id
        .clone();
    assert_eq!(
        reopened
            .doc()
            .topic(toc_item_key)
            .unwrap()
            .extra
            .get("href")
            .and_then(Value::as_str),
        Some(format!("xmind:#{merged_root_id}").as_str())
    );

    // 画布 2 中保留样式与映射后的关系线
    let merged_n1 = id(&mut reopened, "带附件节点");
    let merged_n2 = id(&mut reopened, "带图片节点");
    assert_eq!(
        field(&reopened, &merged_n1, "style").unwrap()["properties"]["svg:fill"],
        "#112233"
    );
    let rels = reopened.doc().sheets()[2]
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .unwrap();
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0]["end1Id"], merged_n1);
    assert_eq!(rels[0]["end2Id"], merged_n2);
    assert_eq!(rels[0]["title"], "依赖关系");

    // 迁移过来的附件与图片均能完整导出并逐字节一致
    let out_att = dir.path("merged-att.dat");
    ok(
        &mut reopened,
        "export.saveAttachment",
        json!({ "topic": merged_n1, "path": out_att }),
    );
    assert_eq!(std::fs::read(&out_att).unwrap(), att_bytes);

    let out_img = dir.path("merged-img.png");
    ok(
        &mut reopened,
        "export.saveTopicImage",
        json!({ "topic": merged_n2, "path": out_img }),
    );
    assert_eq!(std::fs::read(&out_img).unwrap(), png_bytes);
}

#[test]
fn data_masking_outputs_independent_file_without_original_sheet_notes_or_attachments() {
    let dir = TempDir::new("mask-independent");
    let secret_file = dir.path("payroll.txt");
    std::fs::write(&secret_file, b"CEO_SALARY_999999").unwrap();

    let mut s = Session::blank_seeded(303);
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "联系 boss@corp.com 13800138000");
    let t2 = add(&mut s, &r, "客户资料");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": t1, "text": "内部备注：hr@corp.com 账号 6222021234567890" }),
    );
    ok(
        &mut s,
        "insert.label",
        json!({ "topic": t1, "label": "13912345678" }),
    );
    ok(
        &mut s,
        "gantt.editByPanel",
        json!({ "topic": t1, "assignees": ["王小明"] }),
    );
    ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t1, "path": secret_file }),
    );
    let rel_id = ok(&mut s, "rel.add", json!({ "topic": [t1, t2] }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut s,
        "rel.editTitle",
        json!({ "relationship": rel_id, "title": "汇报给 cfo@corp.com" }),
    );

    let out_xmind = dir.path("sanitized.xmind");
    let res = ok(
        &mut s,
        "tools.dataMasking",
        json!({ "level": "sensitive", "path": out_xmind, "overwrite": true }),
    );
    assert_eq!(res["independentFile"], true);
    assert_eq!(res["sheets"], 1);
    assert_eq!(res["strippedAttachments"], 1);

    // 检查独立脱敏文件：只有 1 张脱敏画布、无任何机密附件条目、content.json 不含敏感原文
    let sanitized = Session::open(PathBuf::from(&out_xmind).as_path()).unwrap();
    assert_eq!(sanitized.doc().sheets().len(), 1);
    assert!(
        sanitized
            .package()
            .entries()
            .iter()
            .all(|e| !e.name.starts_with("resources/")),
        "独立脱敏包不应携带原敏感附件字节"
    );
    let raw_content = String::from_utf8(
        sanitized
            .package()
            .entry_bytes("content.json")
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    for leak in [
        "boss@corp.com",
        "13800138000",
        "hr@corp.com",
        "6222021234567890",
        "13912345678",
        "王小明",
        "cfo@corp.com",
        "payroll.txt",
    ] {
        assert!(!raw_content.contains(leak), "脱敏文件中仍泄露原文：{leak}");
    }
    assert!(raw_content.contains("b***@corp.com"));
    assert!(raw_content.contains("h***@corp.com"));
    assert!(raw_content.contains("c***@corp.com"));
}

#[test]
fn pitch_video_mp4_writes_real_iso_bmff_video_container_not_json() {
    let dir = TempDir::new("pitch-mp4-real");
    let mut s = Session::blank_seeded(404);
    let r = root(&mut s, 0);
    let c1 = add(&mut s, &r, "演说要点一");
    add(&mut s, &c1, "详细论据");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": r, "text": "开场白备注" }),
    );

    let mp4_path = dir.path("deck.mp4");
    let res = ok(
        &mut s,
        "pitch.video",
        json!({ "path": mp4_path, "secondsPerSlide": 3, "fps": 30, "overwrite": true }),
    );
    assert_eq!(res["container"], "mp4");
    assert_eq!(res["codec"], "mjpeg");
    assert_eq!(res["width"], 1280);
    assert_eq!(res["height"], 720);
    assert_eq!(res["slides"], 3);
    assert_eq!(res["totalSeconds"], 9);

    let bytes = std::fs::read(&mp4_path).unwrap();
    // 绝不是 JSON 对象开头，而是标准 ISO BMFF ftyp + mdat + moov 容器
    assert!(!bytes.starts_with(b"{"));
    assert_eq!(&bytes[4..8], b"ftyp");
    assert!(bytes.windows(4).any(|w| w == b"mdat"));
    assert!(bytes.windows(4).any(|w| w == b"moov"));
    assert!(bytes.windows(4).any(|w| w == b"vide"));
    assert!(bytes.windows(4).any(|w| w == b"jpeg"));
    // 内部确实包含真实 JPEG 帧 SOI 签名
    assert!(bytes.windows(3).any(|w| w == [0xFF, 0xD8, 0xFF]));
}
