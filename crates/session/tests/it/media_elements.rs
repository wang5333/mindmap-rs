use super::*;

#[test]
fn autofill_and_link_refresh_undo_redo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let q1 = add(&mut s, &r, "Q1");

    let af = ok(
        &mut s,
        "edit.autofill",
        json!({ "topic": q1, "count": 3, "target": "siblings" }),
    );
    assert_eq!(af["titles"], json!(["Q2", "Q3", "Q4"]));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    let mon = add(&mut s, &r, "Monday");
    let wk = ok(
        &mut s,
        "edit.autofill",
        json!({ "topic": mon, "count": 2, "pattern": "weekday" }),
    );
    assert_eq!(wk["titles"], json!(["Tuesday", "Wednesday"]));

    ok(
        &mut s,
        "insert.topicLink",
        json!({ "topic": q1, "target": mon }),
    );
    let ref_res = ok(&mut s, "link.refresh", json!({ "topic": q1 }));
    assert_eq!(ref_res["kind"], "topic");
    assert_eq!(ref_res["valid"], true);
    assert_eq!(ref_res["title"], "Monday");
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &q1, "linkPreview").is_none());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(field(&s, &q1, "linkPreview").unwrap()["status"], "ok");
}

#[test]
fn attachment_audio_marker_sticker_illustration_and_local_image() {
    let dir = TempDir::new("media-elements");
    let doc_path = dir.path("spec.txt");
    std::fs::write(&doc_path, b"hello attachment").unwrap();
    let img_path = dir.path("photo.png");
    std::fs::write(&img_path, b"\x89PNG\r\n\x1a\n").unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "媒体节点");

    let att = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t1, "path": doc_path }),
    );
    assert_eq!(att["name"], "spec.txt");
    assert_eq!(att["size"], 16);
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t1, "href").is_none());
    ok(&mut s, "edit.redo", json!({}));

    let aud = ok(
        &mut s,
        "insert.audioNote",
        json!({ "topic": t1, "title": "会议纪要", "durationMs": 12000 }),
    );
    assert_eq!(aud["durationMs"], 12000);
    // 无包内资源的占位引用（embedded=false）按审计要求被真实校验拒绝播放；
    // 真实播放链路的全程验证见 p1_media.rs 的 p1_audio_play_validates_real_resource_format_and_duration。
    assert!(
        run(
            &mut s,
            "audio.play",
            json!({ "topic": t1, "action": "play", "speed": 1.5 })
        )
        .is_err(),
        "无资源的占位音频必须拒绝播放"
    );
    let status = ok(
        &mut s,
        "audio.play",
        json!({ "topic": t1, "action": "status" }),
    );
    assert_eq!(status["resourceReady"], false);

    let cm = ok(
        &mut s,
        "marker.custom",
        json!({ "topic": t1, "name": "VIP", "color": "#FF0000" }),
    );
    assert_eq!(cm["markerId"], "custom-vip");
    let lg = ok(
        &mut s,
        "marker.legend",
        json!({ "enabled": true, "marker": "custom-vip", "description": "高优先级客户" }),
    );
    assert_eq!(lg["enabled"], true);
    assert_eq!(
        lg["legend"]["markers"]["custom-vip"]["name"],
        "高优先级客户"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(sheet_field(&s, 0, "legend").is_none());

    let st = ok(
        &mut s,
        "insert.sticker",
        json!({ "topic": t1, "sticker": "transport-rocket-14", "width": 80, "height": 80 }),
    );
    assert_eq!(st["sticker"], "transport-rocket-14");
    let il = ok(
        &mut s,
        "insert.illustration",
        json!({ "topic": t1, "illustration": "business-team-08" }),
    );
    assert_eq!(il["illustration"], "business-team-08");
    let li = ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t1, "path": img_path, "width": 200 }),
    );
    assert_eq!(li["format"], "png");
    assert_eq!(field(&s, &t1, "image").unwrap()["width"], 200);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &t1, "image").unwrap()["illustrationId"],
        "business-team-08"
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "edit.autofill", json!({ "topic": "x" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "insert.sticker",
            json!({ "topic": "x", "sticker": "star" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

#[test]
fn embedded_attachment_local_image_and_drag_file_survive_save_reopen_after_source_removed() {
    let dir = TempDir::new("embedded-resources-roundtrip");

    // 1. 准备真实本地附件、真实可解码 PNG 图片和拖拽文件
    let att_src = dir.path("report.bin");
    let att_bytes: Vec<u8> = (0u8..=255).collect();
    std::fs::write(&att_src, &att_bytes).unwrap();

    let img_src = dir.path("diagram.png");
    let png_bytes = {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_pixel(12, 8, image::Rgba([30, 144, 255, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };
    std::fs::write(&img_src, &png_bytes).unwrap();

    let drag_src = dir.path("notes.txt");
    let drag_bytes = b"dragged attachment payload \xe4\xb8\xad\xe6\x96\x87".to_vec();
    std::fs::write(&drag_src, &drag_bytes).unwrap();

    // 2. 在空白文档中插入附件、内联附件、本地图片、拖入附件
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t_att = add(&mut s, &r, "附件节点");
    let t_inline = add(&mut s, &r, "内联附件");
    let t_img = add(&mut s, &r, "图片节点");

    let att_res = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t_att, "path": att_src }),
    );
    assert_eq!(att_res["embedded"], true);
    let att_entry = att_res["entry"].as_str().unwrap().to_string();
    assert!(
        att_res["href"]
            .as_str()
            .unwrap()
            .starts_with("xap:resources/")
    );

    let inline_res = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t_inline, "name": "memo.md", "content": "# 标题\n正文" }),
    );
    assert_eq!(inline_res["embedded"], true);
    let inline_entry = inline_res["entry"].as_str().unwrap().to_string();

    let img_res = ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t_img, "path": img_src }),
    );
    assert_eq!(img_res["embedded"], true);
    let img_entry = img_res["entry"].as_str().unwrap().to_string();
    assert!(
        img_res["src"]
            .as_str()
            .unwrap()
            .starts_with("xap:resources/")
    );
    // 自动探测真实像素尺寸
    assert_eq!(field(&s, &t_img, "image").unwrap()["width"], 12);
    assert_eq!(field(&s, &t_img, "image").unwrap()["height"], 8);

    let drag_res = ok(
        &mut s,
        "import.dragFile",
        json!({ "parent": r, "path": drag_src, "mode": "attachment" }),
    );
    assert_eq!(drag_res["embedded"], true);
    let t_drag = drag_res["id"].as_str().unwrap().to_string();
    let drag_entry = drag_res["entry"].as_str().unwrap().to_string();
    assert!(
        drag_res["href"]
            .as_str()
            .unwrap()
            .starts_with("xap:resources/")
    );

    // 3. 保存为 .xmind 并删除全部本地源文件，模拟跨机离线打开
    let xmind_path = dir.path("packed.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind_path }));
    std::fs::remove_file(&att_src).unwrap();
    std::fs::remove_file(&img_src).unwrap();
    std::fs::remove_file(&drag_src).unwrap();

    // 4. 重开 .xmind：验证 manifest.json 登记与逐字节还原
    let mut reopened = Session::open(PathBuf::from(&xmind_path).as_path()).unwrap();
    let manifest_bytes = reopened
        .package()
        .entry_bytes("manifest.json")
        .unwrap()
        .expect("manifest.json 必须存在");
    let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
    let file_entries = manifest["file-entries"].as_object().unwrap();
    for entry in [&att_entry, &inline_entry, &img_entry, &drag_entry] {
        assert!(
            file_entries.contains_key(entry),
            "manifest.json 缺少资源登记：{entry}"
        );
    }

    let out_att = dir.path("extracted.bin");
    ok(
        &mut reopened,
        "export.saveAttachment",
        json!({ "topic": t_att, "path": out_att }),
    );
    assert_eq!(std::fs::read(&out_att).unwrap(), att_bytes);

    let out_inline = dir.path("extracted-memo.md");
    ok(
        &mut reopened,
        "export.saveAttachment",
        json!({ "topic": t_inline, "path": out_inline }),
    );
    assert_eq!(
        std::fs::read(&out_inline).unwrap(),
        "# 标题\n正文".as_bytes()
    );

    let out_drag = dir.path("extracted-drag.txt");
    ok(
        &mut reopened,
        "export.saveAttachment",
        json!({ "topic": t_drag, "path": out_drag }),
    );
    assert_eq!(std::fs::read(&out_drag).unwrap(), drag_bytes);

    let out_img = dir.path("extracted.png");
    ok(
        &mut reopened,
        "export.saveTopicImage",
        json!({ "topic": t_img, "path": out_img }),
    );
    assert_eq!(std::fs::read(&out_img).unwrap(), png_bytes);

    let preview = ok(&mut reopened, "image.preview", json!({ "topic": t_img }));
    assert!(
        preview["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );

    // 5. 在已有包上再次追加新附件并保存，原资源与新资源均保留且登记在 manifest.json
    let extra_src = dir.path("extra.dat");
    std::fs::write(&extra_src, b"second-save-extra").unwrap();
    let t_extra = add(&mut reopened, &r, "二次追加");
    let extra_res = ok(
        &mut reopened,
        "insert.attachment",
        json!({ "topic": t_extra, "path": extra_src }),
    );
    let extra_entry = extra_res["entry"].as_str().unwrap().to_string();
    ok(&mut reopened, "file.save", json!({}));
    std::fs::remove_file(&extra_src).unwrap();

    let reopened2 = Session::open(PathBuf::from(&xmind_path).as_path()).unwrap();
    assert_eq!(
        reopened2
            .package()
            .entry_bytes(&att_entry)
            .unwrap()
            .unwrap(),
        att_bytes
    );
    assert_eq!(
        reopened2
            .package()
            .entry_bytes(&extra_entry)
            .unwrap()
            .unwrap(),
        b"second-save-extra"
    );
    let manifest2: Value = serde_json::from_slice(
        &reopened2
            .package()
            .entry_bytes("manifest.json")
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(manifest2["file-entries"].get(&extra_entry).is_some());
    assert!(manifest2["file-entries"].get(&att_entry).is_some());
}

#[test]
fn audio_note_embeds_real_wav_computes_duration_and_exports_via_save_audio() {
    let dir = TempDir::new("audio-note-real-wav");
    // 构造合法的 1.5 秒 8000 Hz 16-bit 单声道 RIFF/WAVE 文件（data = 24000 字节）
    let sample_rate: u32 = 8000;
    let byte_rate: u32 = sample_rate * 2;
    let data_len: u32 = 24_000; // 1.5 秒 = 1500 ms
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(44 + data_len as usize, 0u8);

    let wav_src = dir.path("voice.wav");
    std::fs::write(&wav_src, &wav).unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let res = ok(
        &mut s,
        "insert.audioNote",
        json!({ "topic": r, "path": wav_src, "title": "现场录音" }),
    );
    assert_eq!(res["embedded"], true);
    assert_eq!(res["durationMs"], 1500);
    assert_eq!(res["bytes"], wav.len());

    let xmind = dir.path("with-audio.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": xmind }));
    std::fs::remove_file(&wav_src).unwrap();

    let mut reopened = Session::open(PathBuf::from(&xmind).as_path()).unwrap();
    let exported = dir.path("out.wav");
    ok(
        &mut reopened,
        "export.saveAudio",
        json!({ "topic": r, "path": exported }),
    );
    assert_eq!(std::fs::read(&exported).unwrap(), wav);
}
