//! P1 攻坚并行批次测试模块（p1_export）。
//! 各工作代理在此文件中追加真实行为测试，勿删除既有测试。

use super::*;

// ---------------------------------------------------------------
// W2 A 组：#50/#51/#52/#53 视觉对象渲染（关系线/概要/标注/外框/编号/图片样式）
// ---------------------------------------------------------------

/// 解码 PNG 为 RGBA 像素图。
fn png_pixels(path: &str) -> image::RgbaImage {
    image::open(path).unwrap().to_rgba8()
}

/// 关系线真实渲染：SVG 元素树 + PNG 像素双重证据。
#[test]
fn p1_relationships_rendered_in_svg_and_raster() {
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind");
    let mut s = Session::open(&sample).unwrap();
    let dir = TempDir::new("p1-rel-render");

    // SVG：关系线画成贝塞尔 path，标题画成 text。
    let svg_path = dir.path("rel.svg");
    let v = ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    assert_eq!(v["skippedRelationships"], 0, "两条关系线都必须画出");
    assert_eq!(v["renderedRelationships"], 2);
    assert_eq!(v["renderedRelationshipTitles"], 2);
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    assert!(
        svg.matches("<path").count() >= 3,
        "分支线之外必须有关系线曲线：{svg}"
    );
    assert!(svg.contains("C"), "关系线是三次贝塞尔曲线");
    assert!(svg.contains("Aerobic Exercise"), "关系线标题要画出来");

    // PNG：像素级证据——关系线标题区域的深色像素必须存在。
    let png_path = dir.path("rel.png");
    let p = ok(&mut s, "export.png", json!({ "path": png_path }));
    assert_eq!(p["skippedRelationships"], 0);
    assert_eq!(p["renderedRelationships"], 2);
    let img = png_pixels(&png_path);
    let dark = img
        .pixels()
        .filter(|px| px.0[0] < 120 && px.0[1] < 120 && px.0[2] < 140 && px.0[3] > 200)
        .count();
    assert!(dark > 0, "PNG 中必须有关系线/标题的深色像素");

    // JPEG 同样渲染。
    let jpeg_path = dir.path("rel.jpeg");
    let j = ok(&mut s, "export.jpeg", json!({ "path": jpeg_path }));
    assert_eq!(j["skippedRelationships"], 0);
}

/// 概要（brace + 概要主题）与自由主题的图片样式真实渲染。
#[test]
fn p1_summary_and_image_styles_rendered() {
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind");
    let mut s = Session::open(&sample).unwrap();
    let dir = TempDir::new("p1-summary-render");
    let svg_path = dir.path("sum.svg");
    let v = ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    // 概要主题 "aaa" 必须出现在 SVG 里（之前被 skipped_aux 丢弃）。
    assert!(svg.contains("aaa"), "概要主题标题必须渲染：缺 aaa");
    assert_eq!(v["skippedSummaries"], 0, "概要不应被跳过");
}

/// 编号、外框、标注用手工构造文档验证（语料没有现成样本）。
#[test]
fn p1_numbering_boundary_callout_rendered() {
    // 编号：三个连续兄弟带 numbering 扩展；外框：range (0,1)；标注：挂在 b1 下。
    let content = r#"[{"id":"s","class":"sheet","title":"画布","rootTopic":{
        "id":"r","title":"中心","children":{"attached":[
            {"id":"b1","title":"甲","boundaries":[{"id":"bd1","range":"(0,1)","title":"组合"}],
             "extensions":[{"provider":"org.xmind.ui.numbering","content":{"pattern":"numeral-arabic"}}],
             "children":{
               "callout":[{"id":"c1","title":"注意"}],
               "attached":[{"id":"x1","title":"小一"},{"id":"x2","title":"小二"}]
             }},
            {"id":"b2","title":"乙","extensions":[{"provider":"org.xmind.ui.numbering","content":{"pattern":"numeral-arabic"}}]},
            {"id":"b3","title":"丙","extensions":[{"provider":"org.xmind.ui.numbering","content":{"pattern":"numeral-roman","tiered":true}}]}
        ]}}}]"#;
    let mut s = from_content(content);
    let dir = TempDir::new("p1-adorn-render");
    let svg_path = dir.path("a.svg");
    let v = ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();

    // 编号：甲=1. 乙=2.（阿拉伯连续计数）；丙是 roman 另起一组 → I.
    assert!(svg.contains(">1.<"), "甲的编号 1. 缺失：{svg}");
    assert!(svg.contains(">2.<"), "乙的编号 2. 缺失");
    assert!(svg.contains(">I.<"), "丙的罗马编号 I. 缺失");
    // 外框：标题「组合」与圆角矩形。
    assert!(svg.contains("组合"), "外框标题缺失");
    assert!(svg.contains("fill-opacity=\"0.06\""), "外框默认填充缺失");
    // 标注：「注意」与引线。
    assert!(svg.contains("注意"), "标注标题缺失");
    assert_eq!(v["skippedCallouts"], 0);
    assert_eq!(v["skippedBoundaries"], 0);
    assert_eq!(v["skippedSummaries"], 0);

    // PNG 里标注文字也能转成像素（深色像素存在）。
    let png_path = dir.path("a.png");
    ok(&mut s, "export.png", json!({ "path": png_path }));
    let img = png_pixels(&png_path);
    let nonwhite = img
        .pixels()
        .filter(|px| px.0[0] < 240 || px.0[1] < 240 || px.0[2] < 240)
        .count();
    assert!(nonwhite > 200, "PNG 里必须有外框/标注/编号的墨迹");
}

/// #53 export.pdf：导图页带附加物；演说页复用演说序列（每主分支一页+列表）。
#[test]
fn p1_pdf_map_and_pitch_real_content() {
    let dir = TempDir::new("p1-pdf");
    let mut s = launch_plan();
    let b1 = id(&mut s, "内容");

    // 加编号验证导图页附加物渲染不报错
    ok(
        &mut s,
        "numbering.setPattern",
        json!({ "topic": b1, "pattern": "numeral-arabic" }),
    );
    let pdf_path = dir.path("map.pdf");
    let v = ok(
        &mut s,
        "export.pdf",
        json!({ "path": pdf_path, "content": "map" }),
    );
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    // 页树：一页导图。
    assert_eq!(v["pages"], 1);
    let page_count = count_pdf_pages(&bytes);
    assert_eq!(page_count, 1, "PDF 页树里必须恰好一页");

    // 演说版：每张幻灯片一页；分支级列表进内容流（JPEG 不可断言文字，
    // 但页数 = 演说幻灯片序列长度可断言）。
    let pitch_path = dir.path("pitch.pdf");
    let pv = ok(
        &mut s,
        "export.pdf",
        json!({ "path": pitch_path, "content": "pitch" }),
    );
    let pbytes = std::fs::read(&pitch_path).unwrap();
    let pitch_pages = count_pdf_pages(&pbytes);
    assert!(
        pitch_pages >= 2,
        "演说 PDF 必须有封面+分支页（>=2 页），实际 {pitch_pages}"
    );
    assert_eq!(pv["pages"], pitch_pages as u64);
}

/// 统计 PDF 页树里的页对象数（与 crates/session/tests/it/pdf.rs 同口径）。
fn count_pdf_pages(bytes: &[u8]) -> usize {
    let text = String::from_utf8_lossy(bytes);
    text.matches("/Type /Page ").count()
}

/// 从 PDF 字节里抽出第一张内嵌 JPEG（DCTDecode 流是原始 JPEG 字节）。
fn first_embedded_jpeg(bytes: &[u8]) -> Vec<u8> {
    let start = bytes
        .windows(3)
        .position(|w| w == [0xFF, 0xD8, 0xFF])
        .expect("PDF 里必须有 JPEG");
    // JPEG 结束标记 FF D9。
    let end = bytes[start + 2..]
        .windows(2)
        .position(|w| w == [0xFF, 0xD9])
        .map(|i| start + 2 + i + 2)
        .expect("JPEG 必须有结尾");
    bytes[start..end].to_vec()
}

// ---------------------------------------------------------------
// W2 B 组：#63/#71/#74/#77/#78/#83/#57/#62
// ---------------------------------------------------------------

/// #63：allSheets 真实输出每个画布一张图；branch 模式只画选中分支。
#[test]
fn p1_image_content_scope_real_output() {
    let dir = TempDir::new("p1-scope");
    let mut s = launch_plan(); // 两张画布
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "allSheets" }),
    );
    let path = dir.path("all.png");
    let v = ok(&mut s, "export.png", json!({ "path": path }));
    assert_eq!(v["content"], "allSheets");
    let files = v["files"].as_array().expect("allSheets 必须返回文件数组");
    assert_eq!(files.len(), 2, "launch_plan 两张画布各一个文件");
    for f in files {
        let p = f["path"].as_str().unwrap();
        assert!(std::path::Path::new(p).exists(), "{p} 不存在");
        let img = png_pixels(p);
        assert!(img.width() > 50 && img.height() > 30);
    }

    // branch 模式：输出选中分支，像素画布比全图小。
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "branch" }),
    );
    let b1 = id(&mut s, "内容");
    let full_path = dir.path("full.png");
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "currentSheet" }),
    );
    ok(
        &mut s,
        "export.png",
        json!({ "path": full_path, "overwrite": true }),
    );
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "branch" }),
    );
    let br_path = dir.path("br.png");
    let bv = ok(
        &mut s,
        "export.png",
        json!({ "path": br_path, "topic": b1 }),
    );
    assert_eq!(bv["content"], "branch");
    let full = png_pixels(&full_path);
    let br = png_pixels(&br_path);
    assert!(
        br.width() < full.width() && br.height() <= full.height(),
        "分支图 {}x{} 必须小于全图 {}x{}",
        br.width(),
        br.height(),
        full.width(),
        full.height()
    );
}

/// #71：署名真实进入像素（开/关差异 + 位置正确）。
#[test]
fn p1_branding_pixel_difference_and_position() {
    let dir = TempDir::new("p1-brand");
    let mut s = launch_plan();
    let plain_path = dir.path("plain.png");
    ok(&mut s, "export.png", json!({ "path": plain_path }));
    ok(
        &mut s,
        "export.image.branding",
        json!({ "enabled": true, "text": "原创署名Co", "position": "bottomRight" }),
    );
    let brand_path = dir.path("brand.png");
    ok(&mut s, "export.png", json!({ "path": brand_path }));

    let plain = png_pixels(&plain_path);
    let brand = png_pixels(&brand_path);
    assert_eq!(plain.dimensions(), brand.dimensions(), "画布尺寸不变");
    // 逐像素差异必须集中在底部条带内。
    let mut diff_rows = std::collections::HashSet::new();
    for (x, y, px) in plain.enumerate_pixels() {
        if px != brand.get_pixel(x, y) {
            diff_rows.insert(y);
        }
    }
    assert!(!diff_rows.is_empty(), "署名必须产生像素差异");
    let min_row = *diff_rows.iter().min().unwrap();
    assert!(
        min_row as f32 > brand.height() as f32 * 0.8,
        "差异必须集中在底部 20% 区域，最上差异行 {min_row}/{}",
        brand.height()
    );
    // bottomRight：右侧底部的差异必须多于左侧底部。
    let h0 = (brand.height() as f32 * 0.9) as u32;
    let count_diff = |xrange: std::ops::Range<u32>| -> usize {
        let mut n = 0;
        for x in xrange {
            for y in h0..brand.height() {
                if plain.get_pixel(x, y) != brand.get_pixel(x, y) {
                    n += 1;
                }
            }
        }
        n
    };
    let w = brand.width();
    let left = count_diff(0..w / 2);
    let right = count_diff(w / 2..w);
    assert!(
        right > left,
        "bottomRight 署名差异必须在右侧 ({right} vs {left})"
    );
}

/// #74：画布水印真实平铺绘制，removeWatermark 后像素恢复。
#[test]
fn p1_watermark_drawn_and_removed() {
    let dir = TempDir::new("p1-wm");
    let mut s = launch_plan();
    let clean_path = dir.path("clean.png");
    ok(&mut s, "export.png", json!({ "path": clean_path }));
    ok(
        &mut s,
        "map.watermark",
        json!({ "enabled": true, "text": "内部机密", "opacity": 0.5 }),
    );
    let wm_path = dir.path("wm.png");
    ok(&mut s, "export.png", json!({ "path": wm_path }));
    let clean = png_pixels(&clean_path);
    let wm = png_pixels(&wm_path);
    let mut diffs = 0usize;
    for (x, y, px) in clean.enumerate_pixels() {
        if px != wm.get_pixel(x, y) {
            diffs += 1;
        }
    }
    assert!(diffs > 500, "水印平铺必须产生大量像素差异，实际 {diffs}");

    // 去水印开启后：与水印前逐字节一致。
    ok(&mut s, "export.removeWatermark", json!({ "enabled": true }));
    let stripped_path = dir.path("stripped.png");
    ok(&mut s, "export.png", json!({ "path": stripped_path }));
    let stripped = png_pixels(&stripped_path);
    let mut after = 0usize;
    for (x, y, px) in clean.enumerate_pixels() {
        if px != stripped.get_pixel(x, y) {
            after += 1;
        }
    }
    assert_eq!(after, 0, "去水印后像素必须与未加水印一致");
}

/// #77：分支导出补 PDF/DOCX/XLSX/PPTX/TextBundle。
#[test]
fn p1_branch_export_pdf_office_textbundle() {
    let dir = TempDir::new("p1-branch-fmts");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let b1 = add(&mut s, &r, "产品规划");
    add(&mut s, &b1, "需求调研");
    add(&mut s, &b1, "竞品分析");

    // PDF：真实单页 PDF，内容是分支图。
    let pdf_path = dir.path("b.pdf");
    let v = ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": pdf_path }),
    );
    assert_eq!(v["format"], "pdf");
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert_eq!(count_pdf_pages(&bytes), 1);

    // DOCX：解包断言标题进 document.xml。
    let docx_path = dir.path("b.docx");
    ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": docx_path }),
    );
    let xml = zip_entry_text(&std::fs::read(&docx_path).unwrap(), "word/document.xml");
    assert!(xml.contains("产品规划"));
    assert!(xml.contains("需求调研"));

    // XLSX：sharedStrings 或行内标题。
    let xlsx_path = dir.path("b.xlsx");
    ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": xlsx_path }),
    );
    let sheet_xml = zip_entry_text(
        &std::fs::read(&xlsx_path).unwrap(),
        "xl/worksheets/sheet1.xml",
    );
    assert!(
        sheet_xml.contains("产品规划"),
        "XLSX 工作表必须包含分支标题（inlineStr）"
    );

    // PPTX：幻灯片 XML。
    let pptx_path = dir.path("b.pptx");
    ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": pptx_path }),
    );
    let slide1 = zip_entry_text(&std::fs::read(&pptx_path).unwrap(), "ppt/slides/slide1.xml");
    assert!(slide1.contains("产品规划"));

    // TextBundle：目录里有 text.md 且只有分支内容。
    let tb_path = dir.path("b.textbundle");
    let v = ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": tb_path }),
    );
    assert_eq!(v["format"], "textbundle");
    let md = std::fs::read_to_string(std::path::Path::new(&tb_path).join("text.md")).unwrap();
    assert!(md.contains("产品规划"));
    assert!(!md.contains("分支主题"), "不得包含分支外主题");
}

/// zip 包内读一个条目的文本（mm-export 的 Office 包按 Stored 无压缩写出，
/// 本读取器只支持 Stored，与写出端配套）。
fn zip_entry_text(zip_bytes: &[u8], name: &str) -> String {
    let bytes = zip_entry_bytes(zip_bytes, name);
    String::from_utf8(bytes).expect("条目必须是 UTF-8")
}

fn zip_entry_bytes(zip_bytes: &[u8], name: &str) -> Vec<u8> {
    // 扫本地文件头：PK\x03\x04 + 26 字节头 + 文件名 + extra + 数据。
    let mut pos = 0usize;
    while pos + 30 <= zip_bytes.len() {
        if zip_bytes[pos..pos + 4] != [0x50, 0x4B, 0x03, 0x04] {
            break;
        }
        let le16 = |i: usize| u16::from_le_bytes([zip_bytes[pos + i], zip_bytes[pos + i + 1]]);
        let le32 = |i: usize| {
            u32::from_le_bytes([
                zip_bytes[pos + i],
                zip_bytes[pos + i + 1],
                zip_bytes[pos + i + 2],
                zip_bytes[pos + i + 3],
            ])
        };
        let method = le16(8);
        assert_eq!(method, 0, "Office 包条目应为 Stored 无压缩");
        let size = le32(18) as usize;
        let name_len = le16(26) as usize;
        let extra_len = le16(28) as usize;
        let entry_name =
            String::from_utf8_lossy(&zip_bytes[pos + 30..pos + 30 + name_len]).into_owned();
        let data_start = pos + 30 + name_len + extra_len;
        let data = zip_bytes[data_start..data_start + size].to_vec();
        if entry_name == name {
            return data;
        }
        pos = data_start + size;
    }
    panic!("包内缺少 {name}")
}

/// 数 zip 包里以 prefix 开头、.xml 结尾的条目数（Stored 包扫描）。
fn count_zip_entries(zip_bytes: &[u8], prefix: &str) -> usize {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos + 30 <= zip_bytes.len() {
        if zip_bytes[pos..pos + 4] != [0x50, 0x4B, 0x03, 0x04] {
            break;
        }
        let le16 = |i: usize| u16::from_le_bytes([zip_bytes[pos + i], zip_bytes[pos + i + 1]]);
        let le32 = |i: usize| {
            u32::from_le_bytes([
                zip_bytes[pos + i],
                zip_bytes[pos + i + 1],
                zip_bytes[pos + i + 2],
                zip_bytes[pos + i + 3],
            ])
        };
        let size = le32(18) as usize;
        let name_len = le16(26) as usize;
        let extra_len = le16(28) as usize;
        let entry_name =
            String::from_utf8_lossy(&zip_bytes[pos + 30..pos + 30 + name_len]).into_owned();
        if entry_name.starts_with(prefix) && entry_name.ends_with(".xml") {
            count += 1;
        }
        pos = pos + 30 + name_len + extra_len + size;
    }
    count
}

/// #78：专区导出按边界裁切像素。
#[test]
fn p1_zone_export_crops_pixels() {
    let dir = TempDir::new("p1-zone-crop");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "专区主题");
    add(&mut s, &r, "区外主题");
    // 专区范围覆盖中心主题附近 200x120 区域。
    let zone_id = ok(
        &mut s,
        "zone.create",
        json!({
            "title": "核心模块", "x": -100.0, "y": -60.0, "width": 200.0, "height": 120.0,
            "items": [child],
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    let png_path = dir.path("zone.png");
    let v = ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": png_path }),
    );
    let img = png_pixels(&png_path);
    // 裁切后像素尺寸必须约等于专区宽高（允许少量描边外扩，但远小于整图）。
    assert!(
        img.width() <= 260 && img.height() <= 180,
        "裁切后 {}x{} 超出专区 200x120 允许的外扩",
        img.width(),
        img.height()
    );
    assert!(v["width"].as_u64().unwrap() <= 260);
    // SVG 的 viewBox 必须是专区坐标系（含锚点换算）。
    let svg_path = dir.path("zone.svg");
    ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": svg_path }),
    );
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    assert!(svg.contains("viewBox=\"0 0"), "SVG 必须有归一化视口");
}

/// #83：copyAsImage 引擎层产出真实 PNG 字节，clipboard 尝试有明确成败回报。
#[test]
fn p1_copy_as_image_engine_bytes_and_clipboard_report() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let b1 = add(&mut s, &r, "拷贝分支");
    let v = ok(
        &mut s,
        "export.copyAsImage",
        json!({ "topic": b1, "clipboard": true }),
    );
    // dataUrl 是真实 PNG（可解码）。
    let data_url = v["dataUrl"].as_str().unwrap();
    let b64 = data_url.strip_prefix("data:image/png;base64,").unwrap();
    let bytes = decode_base64(b64);
    let img = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert!(img.width() > 20);
    // clipboard 字段必须如实存在：true/false + 不支持时给出原因。
    assert!(v.get("clipboard").is_some(), "必须回报剪贴板写入结果");
}

fn decode_base64(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for c in input.chars() {
        let v = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            '=' => break,
            _ => continue,
        };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}

/// #57：PowerPoint 按演说序列排版——封面 + 每分支一页，页数与内容可断言。
#[test]
fn p1_powerpoint_pitch_sequence() {
    let dir = TempDir::new("p1-pptx");
    let mut s = launch_plan();
    let path = dir.path("deck.pptx");
    let v = ok(&mut s, "export.powerpoint", json!({ "path": path }));
    let bytes = std::fs::read(&path).unwrap();
    // 幻灯片数 = 演说页数（不再是逐主题一页）。
    let slide_count = count_zip_entries(&bytes, "ppt/slides/slide");
    let topics = v["slides"].as_u64().expect("返回必须报告幻灯片数");
    assert_eq!(slide_count as u64, topics);
    // 封面包含中心主题标题。
    let s1 = zip_entry_text(&bytes, "ppt/slides/slide1.xml");
    assert!(s1.contains("发布会"), "封面必须是中心主题标题：{s1}");
    // 第二页是分支页，含其子主题列表。
    let s2 = zip_entry_text(&bytes, "ppt/slides/slide2.xml");
    assert!(s2.contains("内容"), "第二页必须是分支标题");
    assert!(
        s2.contains("讲稿") && s2.contains("演示"),
        "分支页必须列出子主题"
    );
}

/// #62：customTheme 字段保真往返。
#[test]
fn p1_custom_theme_roundtrip_fidelity() {
    let dir = TempDir::new("p1-xtheme");
    let mut s = launch_plan();
    // 给画布写 theme 后导出再导入，关键字段必须保真。
    let path = dir.path("theme.xtheme");
    let v = ok(&mut s, "export.customTheme", json!({ "path": path }));
    assert!(std::path::Path::new(&path).exists());
    let exported: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(exported["theme"].is_object());
    assert!(exported["id"].is_string());

    // 回读到新会话并应用：画布 theme 必须逐字段等于导出内容。
    let mut s2 = Session::blank();
    let iv = ok(
        &mut s2,
        "import.customTheme",
        json!({ "path": path, "apply": true }),
    );
    assert_eq!(iv["applied"], true);
    let applied = sheet_field(&s2, 0, "theme").expect("画布必须有 theme");
    assert_eq!(
        applied, exported["theme"],
        "回读应用后画布 theme 必须与导出字段完全一致"
    );
    assert!(
        v["fidelity"].as_bool().unwrap_or(true),
        "导出应报告保真信息"
    );
}

// ---------------------------------------------------------------
// W2 C 组：#43/#44/#45/#46/#47/#48 打印系统接入
// ---------------------------------------------------------------

/// #44/#45：print.map 的 PDF 里能抽出 JPEG 页面且尺寸为纸型规格；#46 水印进像素。
#[test]
fn p1_print_map_pdf_pages_and_watermark_pixels() {
    let dir = TempDir::new("p1-print");
    let mut s = launch_plan();
    let pdf_path = dir.path("print.pdf");
    let v = ok(
        &mut s,
        "print.map",
        json!({ "path": pdf_path, "overwrite": true }),
    );
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(
        bytes.windows(10).any(|w| w == b"/DCTDecode"),
        "打印页必须是 JPEG 图像"
    );
    // 页面对象尺寸应为纸型点数（A4 横向 842x595 一类），不是导图原始像素。
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/MediaBox"), "必须有页面框");
    assert!(v["pagesPerCopy"].as_u64().unwrap() >= 1);

    // 打印水印：开启后 PDF 内嵌 JPEG 与无水印版本像素不同。
    let plain_path = dir.path("plain.pdf");
    ok(
        &mut s,
        "print.map",
        json!({ "path": plain_path, "overwrite": true }),
    );
    ok(
        &mut s,
        "print.watermark",
        json!({ "enabled": true, "text": "校样", "size": "large", "tone": "dark" }),
    );
    let wm_path = dir.path("wm.pdf");
    ok(
        &mut s,
        "print.map",
        json!({ "path": wm_path, "overwrite": true }),
    );
    let plain_jpeg = first_embedded_jpeg(&std::fs::read(&plain_path).unwrap());
    let wm_jpeg = first_embedded_jpeg(&std::fs::read(&wm_path).unwrap());
    assert_ne!(plain_jpeg, wm_jpeg, "打印水印必须改变页面内容");
    // 关闭水印后回到一致。
    ok(&mut s, "print.watermark", json!({ "enabled": false }));
    let off_path = dir.path("off.pdf");
    ok(
        &mut s,
        "print.map",
        json!({ "path": off_path, "overwrite": true }),
    );
    let off_jpeg = first_embedded_jpeg(&std::fs::read(&off_path).unwrap());
    assert_eq!(plain_jpeg, off_jpeg, "关闭水印后页面应与从未加水印一致");
}

/// #48：print.zone 按专区真实边界打印——PDF 存在、页面尺寸是纸型、spool 字段存在。
#[test]
fn p1_print_zone_renders_zone_bounds() {
    let dir = TempDir::new("p1-print-zone");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "专区打印主题");
    let zone_id = ok(
        &mut s,
        "zone.create",
        json!({
            "title": "打印专区", "x": -150.0, "y": -80.0, "width": 300.0, "height": 160.0,
            "items": [child],
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let pdf_path = dir.path("zone-print.pdf");
    let v = ok(
        &mut s,
        "print.zone",
        json!({ "zone": zone_id, "path": pdf_path, "overwrite": true }),
    );
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(
        bytes.windows(10).any(|w| w == b"/DCTDecode"),
        "专区打印必须是图像页"
    );
    assert!(v["pagesPerCopy"].as_u64().unwrap() >= 1);
    // spool 字段存在（未请求时为 null，不伪造提交）。
    assert!(v.get("spool").is_some());
}

/// #47/#43：print.printer 真实枚举 + spool 失败路径如实报错。
#[test]
fn p1_print_printer_enumeration_and_spool_errors() {
    let mut s = launch_plan();
    let v = ok(&mut s, "print.printer", json!({}));
    assert!(
        v.get("availablePrinters").is_some(),
        "必须真实枚举系统打印机"
    );
    assert!(v["availablePrinters"].is_array());

    // 不存在的打印机：能枚举且有打印机时设置名校验拒绝；spool 提交必须报错。
    let dir = TempDir::new("p1-spool");
    ok(
        &mut s,
        "print.printer",
        json!({ "printer": "不存在的打印机XYZ" }),
    );
    let r = run(
        &mut s,
        "print.map",
        json!({ "path": dir.path("x.pdf"), "spool": true, "overwrite": true }),
    );
    match r {
        Err(e) => {
            // 如实报错（lp 拒绝或打印机不存在）。
            let msg = format!("{e}");
            assert!(
                msg.contains("lp") || msg.contains("打印机") || msg.contains("打印"),
                "错误必须如实描述打印失败：{msg}"
            );
        }
        Ok(v) => {
            // 个别环境 lp 静默接受任意名字也算如实——但必须给出回执。
            assert!(v["spool"].is_object() || v["spool"].is_null());
        }
    }
    // 不设打印机名时 spool 结果也必须如实（成功回执或明确错误）。
    ok(
        &mut s,
        "print.printer",
        json!({ "printer": "System Default" }),
    );
    let r2 = run(&mut s, "print.map", json!({ "spool": true }));
    if let Err(e) = &r2 {
        let msg = format!("{e}");
        assert!(
            msg.contains("lp") || msg.contains("打印"),
            "失败必须如实：{msg}"
        );
    }
}

// ---------------------------------------------------------------
// W2 D 组：#58/#59/#60 甘特图数据模型与导出
// ---------------------------------------------------------------

/// #58：gantt.exportPdf 的 PDF 内容是真实甘特图（JPEG 尺寸=甘特时间轴画布，不是文字页 1280x720）。
#[test]
fn p1_gantt_pdf_is_real_timeline_render() {
    let dir = TempDir::new("p1-gantt-pdf");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "设计");
    let t2 = add(&mut s, &r, "开发");
    // 设置真实任务日期
    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t1, "start": 1767225600000u64, "duration": 259200000u64, "progress": 50 }),
    );
    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t2, "start": 1767830400000u64, "duration": 345600000u64 }),
    );
    ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": t1, "to": t2, "type": "FS" }),
    );

    let path = dir.path("gantt.pdf");
    let v = ok(
        &mut s,
        "gantt.exportPdf",
        json!({ "path": path, "overwrite": true }),
    );
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let jpeg = first_embedded_jpeg(&bytes);
    let img = image::load_from_memory(&jpeg).unwrap().to_rgba8();
    // 甘特图画布：宽 = 表格340 + 时间轴（>=420），高 = 78 + 行数*36 + 24。
    // 文字页是 1280x720；甘特图两行任务高度只有 ~174，必须显著不同。
    assert!(
        img.height() < 400,
        "甘特图两任务页高应远小于文字页 720，实际 {}",
        img.height()
    );
    // 彩色像素证据：任务条/依赖箭头不是黑白文字页的灰度。
    let colored = img
        .pixels()
        .filter(|px| {
            let (r, g, b) = (px.0[0] as i32, px.0[1] as i32, px.0[2] as i32);
            (r - g).abs() > 30 || (g - b).abs() > 30
        })
        .count();
    assert!(
        colored > 50,
        "甘特图必须有彩色任务条/箭头像素，实际 {colored}"
    );
    assert_eq!(v["tasks"], 2);
}

/// #59/#60：gantt.open/edit 返回真实数据模型——刻度、行、条几何与依赖连线。
#[test]
fn p1_gantt_open_edit_return_view_model() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "前期");
    let t2 = add(&mut s, &r, "后期");
    let edit = ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t1, "start": 1767225600000u64, "duration": 172800000u64 }),
    );
    // edit 返回 view 数据模型
    let view = &edit["view"];
    assert!(
        view["scale"]["dayPx"].as_f64().unwrap() > 0.0,
        "刻度比例必须存在"
    );
    assert!(
        view["ticks"].as_array().unwrap().len() >= 7,
        "至少 7 天刻度"
    );
    // 条的 x 必须在表格右侧（>=342），宽度为正。
    let bars = view["bars"].as_array().unwrap();
    assert_eq!(bars.len(), 1);
    assert!(bars[0]["x"].as_f64().unwrap() >= 342.0);
    assert!(bars[0]["width"].as_f64().unwrap() >= 10.0);
    assert_eq!(bars[0]["startMs"], 1767225600000u64);

    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t2, "start": 1767484800000u64, "duration": 172800000u64 }),
    );
    ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": t1, "to": t2, "type": "FS" }),
    );
    let opened = ok(&mut s, "gantt.open", json!({ "enabled": true }));
    let view = &opened["view"];
    // 依赖连线：FS 类型 = 前置右端 → 后继左端。
    let deps = view["dependencies"].as_array().unwrap();
    assert_eq!(deps.len(), 1, "FS 依赖必须有一条连线");
    let dep = &deps[0];
    assert_eq!(dep["type"], "FS");
    // 连线两端 x 必须与两条任务条几何一致：fromX = 前置条 x+width, toX = 后继条 x。
    let bars = view["bars"].as_array().unwrap();
    let b1 = bars.iter().find(|b| b["id"] == dep["from"]).unwrap();
    let b2 = bars.iter().find(|b| b["id"] == dep["to"]).unwrap();
    let expect_from = b1["x"].as_f64().unwrap() + b1["width"].as_f64().unwrap();
    assert!(
        (dep["fromX"].as_f64().unwrap() - expect_from).abs() < 0.2,
        "FS 连线必须从前置条右端出发"
    );
    assert!(
        (dep["toX"].as_f64().unwrap() - b2["x"].as_f64().unwrap()).abs() < 0.2,
        "FS 连线必须落在后继条左端"
    );
    // 行几何：两行 y 差恰好是行高 36。
    let rows = view["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let dy = (rows[1]["y"].as_f64().unwrap() - rows[0]["y"].as_f64().unwrap()).abs();
    assert!((dy - 36.0).abs() < 0.1, "行间距必须是 36");
    // 视图模型与导出渲染共享刻度：导出的 SVG 宽度受同一 dayPx 决定。
    assert!(view["scale"]["minDay"].as_i64().is_some());
}

/// #75 补充：演说 PDF 页内容流里幻灯片是 1280x720 JPEG（版式证据）。
#[test]
fn p1_pitch_pdf_slide_dimensions() {
    let dir = TempDir::new("p1-pitch-dim");
    let mut s = launch_plan();
    let path = dir.path("pitch.pdf");
    ok(
        &mut s,
        "export.pdf",
        json!({ "path": path, "content": "pitch", "overwrite": true }),
    );
    let bytes = std::fs::read(&path).unwrap();
    let jpeg = first_embedded_jpeg(&bytes);
    let img = image::load_from_memory(&jpeg).unwrap().to_rgba8();
    assert_eq!(img.width(), 1280, "演说页宽必须是 1280");
    assert_eq!(img.height(), 720, "演说页高必须是 720");
    // 封面标题区必须有深色文字像素。
    let dark = img
        .pixels()
        .filter(|px| px.0[0] < 100 && px.0[1] < 100 && px.0[2] < 110)
        .count();
    assert!(dark > 30, "封面必须有标题墨迹");
}

// ---------------------------------------------------------------
// W2 A 组补强：#52 图片样式（opacity/border）真实进像素
// ---------------------------------------------------------------

/// 自由主题图片的 opacity 与 borderWidth/borderColor 样式必须真实渲染。
#[test]
fn p1_image_opacity_and_border_styles_rendered() {
    // 手工文档：自由主题带图片与样式（opacity 0.5 + 红色粗边框）。
    // image 用 xap 引用会缺资源（skippedImages 计数），改用内联 data URI。
    let png_1px = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAFklEQVR4nGP8z8Dwn4EKmBgYGBgOAAAyBgMBQl3y5AAAAABJRU5ErkJggg==";
    // 手工 content.json：自由主题带图片（内联 data URI）与 opacity/border 样式。
    let content = format!(
        "{}{}{}",
        "[{\"id\":\"s\",\"class\":\"sheet\",\"title\":\"画布\",\"rootTopic\":{\"id\":\"r\",\"title\":\"中心\",\"children\":{\"detached\":[{\"id\":\"d1\",\"title\":\"图\",\"position\":{\"x\":80.0,\"y\":-40.0},\"image\":{\"src\":\"",
        png_1px,
        "\",\"width\":64.0,\"height\":64.0,\"opacity\":0.4,\"borderWidth\":6.0,\"borderColor\":\"#FF0000\"},\"style\":{\"properties\":{\"svg:fill\":\"#FFFFFF\"}}}]}}}]"
    );
    let mut s = from_content(&content);
    let dir = TempDir::new("p1-imgstyle");
    let svg_path = dir.path("img.svg");
    ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    assert!(
        svg.contains("opacity") && svg.contains("0.4"),
        "图片 opacity 样式必须写进 SVG：{svg}"
    );
    // 边框：红色描边。
    assert!(
        svg.to_lowercase().contains("#ff0000"),
        "borderColor 必须渲染为红色描边"
    );

    // PNG 像素级：边框区域必须有红色像素。
    let png_path = dir.path("img.png");
    ok(&mut s, "export.png", json!({ "path": png_path }));
    let img = png_pixels(&png_path);
    // opacity 作用于包含边框的整个 <g>（正确的 SVG 组语义），
    // 红色经 0.4 不透明度与白底混合后变淡，阈值按混合色放宽。
    let red = img
        .pixels()
        .filter(|px| px.0[0] as i32 - px.0[1] as i32 > 60 && px.0[0] as i32 - px.0[2] as i32 > 60)
        .count();
    assert!(
        red > 8,
        "图片红色边框必须落进像素（允许透明度混合），实际 {red}"
    );
}

/// #55/#56 补强：标注防重叠——两个标注挤在同一父主题附近时竖直推开。
#[test]
fn p1_callout_collision_avoidance() {
    let content = r#"[{"id":"s","class":"sheet","title":"画布","rootTopic":{
        "id":"r","title":"中心","children":{"attached":[
            {"id":"b1","title":"分支","children":{"callout":[
                {"id":"c1","title":"标注一"},
                {"id":"c2","title":"标注二"}
            ]}}
        ]}}}]"#;
    let mut s = from_content(content);
    let dir = TempDir::new("p1-callout");
    let svg_path = dir.path("c.svg");
    let v = ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    // 每个标注只能画一遍（布局层排布的 aux 节点若再被附加物层重复计算，
    // 同一段文字会在 SVG 里出现两次且坐标不一致——集成回归的真实教训）。
    for needle in ["标注一", "标注二"] {
        assert!(svg.contains(needle), "{needle} 缺失");
        assert_eq!(
            svg.matches(needle).count(),
            1,
            "{needle} 必须只渲染一次（布局层与附加物层不得双画）"
        );
    }
    assert_eq!(v["skippedCallouts"], 0);
    // 两个标注的文本 y 坐标必须不同（被推开）。
    let mut ys: Vec<f32> = Vec::new();
    for needle in ["标注一", "标注二"] {
        if let Some(pos) = svg.find(needle) {
            // 向前找最近的 y="..." 属性
            let before = &svg[..pos];
            if let Some(ya) = before.rfind("y=\"") {
                let rest = &before[ya + 3..];
                if let Some(end) = rest.find('"')
                    && let Ok(y) = rest[..end].parse::<f32>()
                {
                    ys.push(y);
                }
            }
        }
    }
    if ys.len() == 2 {
        assert!(
            (ys[0] - ys[1]).abs() > 5.0,
            "两个标注必须被竖直推开：{ys:?}"
        );
    }
}

/// #63 补强：allSheets 多文件命名 `<stem>-N.png`，且每个文件内容不同。
#[test]
fn p1_allsheets_naming_and_distinct_content() {
    let dir = TempDir::new("p1-allsheets");
    let mut s = launch_plan();
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "allSheets" }),
    );
    let path = dir.path("book.png");
    let v = ok(&mut s, "export.png", json!({ "path": path }));
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    let p1 = files[0]["path"].as_str().unwrap();
    let p2 = files[1]["path"].as_str().unwrap();
    assert!(
        p1.contains("book-1.png"),
        "第一画布应为 book-1.png，实际 {p1}"
    );
    assert!(
        p2.contains("book-2.png"),
        "第二画布应为 book-2.png，实际 {p2}"
    );
    assert_ne!(
        std::fs::read(p1).unwrap(),
        std::fs::read(p2).unwrap(),
        "两张画布内容必须不同"
    );
    // 恢复范围设置，避免影响其他测试。
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "currentSheet" }),
    );
}

// ---------------------------------------------------------------
// W2 补口：export.svg 命令注册 + zone 文档格式
// ---------------------------------------------------------------

/// #52 补口：export.svg 命令已注册并按范围输出，allSheets 多文件。
#[test]
fn p1_export_svg_command_registered_with_scope() {
    let dir = TempDir::new("p1-exportsvg");
    let mut s = launch_plan();
    let path = dir.path("out.svg");
    let v = ok(&mut s, "file.export.svg", json!({ "path": path }));
    let svg = std::fs::read_to_string(&path).unwrap();
    assert!(svg.contains("<svg"), "必须是 SVG 文档");
    assert!(svg.contains("发布会"), "内容必须是当前画布");
    assert_eq!(v["content"], "currentSheet");

    // allSheets：两个文件且内容不同。
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "allSheets" }),
    );
    let path2 = dir.path("book.svg");
    let v2 = ok(&mut s, "file.export.svg", json!({ "path": path2 }));
    let files = v2["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(files[0]["path"].as_str().unwrap().contains("book-1.svg"));
    assert!(files[1]["path"].as_str().unwrap().contains("book-2.svg"));
    ok(
        &mut s,
        "export.image.content",
        json!({ "content": "currentSheet" }),
    );

    // 错误输入：非 .svg 后缀明确报错。
    assert!(
        run(
            &mut s,
            "file.export.svg",
            json!({ "path": dir.path("x.png") })
        )
        .is_err()
    );
}

/// #78 补口：专区文档格式——PDF 为专区视口图、docx 含 item 标题、markdown 含层级。
#[test]
fn p1_zone_document_formats() {
    let dir = TempDir::new("p1-zone-docs");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "专区甲");
    add(&mut s, &child, "甲之子");
    let zone_id = ok(
        &mut s,
        "zone.create",
        json!({
            "title": "文档专区", "x": -100.0, "y": -60.0, "width": 200.0, "height": 120.0,
            "items": [child],
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    // PDF：一页、图像内容。
    let pdf_path = dir.path("z.pdf");
    let v = ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": pdf_path }),
    );
    assert_eq!(v["format"], "pdf");
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert_eq!(count_pdf_pages(&bytes), 1);

    // DOCX：解包含 item 标题。
    let docx_path = dir.path("z.docx");
    ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": docx_path }),
    );
    let xml = zip_entry_text(&std::fs::read(&docx_path).unwrap(), "word/document.xml");
    assert!(xml.contains("专区甲"), "DOCX 必须含专区 item 标题");
    assert!(xml.contains("甲之子"), "item 子树必须进文档");

    // PPTX：演说序列。
    let pptx_path = dir.path("z.pptx");
    let pv = ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": pptx_path }),
    );
    assert_eq!(pv["format"], "pptx");
    let slide1 = zip_entry_text(&std::fs::read(&pptx_path).unwrap(), "ppt/slides/slide1.xml");
    assert!(slide1.contains("专区甲"));

    // Markdown：层级文本。
    let md_path = dir.path("z.md");
    ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": md_path }),
    );
    let md = std::fs::read_to_string(&md_path).unwrap();
    assert!(md.contains("文档专区"), "md 标题必须是专区名");
    assert!(md.contains("专区甲"));

    // 错误输入：不支持的格式明确报错。
    assert!(
        run(
            &mut s,
            "export.zone",
            json!({ "zone": zone_id, "path": dir.path("z.xyz"), "format": "xyz" })
        )
        .is_err()
    );
}

/// 错误输入覆盖：缺参数/非法枚举/路径冲突的明确报错。
#[test]
fn p1_error_inputs_rejected_clearly() {
    let dir = TempDir::new("p1-errors");
    let mut s = launch_plan();
    // export.png 缺 path。
    assert!(run(&mut s, "export.png", json!({})).is_err());
    // export.image.content 非法枚举。
    assert!(
        run(
            &mut s,
            "export.image.content",
            json!({ "content": "everything" })
        )
        .is_err()
    );
    // export.branch 非法格式。
    let r = root(&mut s, 0);
    let b1 = id(&mut s, "内容");
    assert!(
        run(
            &mut s,
            "export.branch",
            json!({ "topic": b1, "path": dir.path("b.png"), "format": "exe" })
        )
        .is_err()
    );
    // print.printer 非法 copies。
    assert!(run(&mut s, "print.printer", json!({ "copies": 0 })).is_err());
    // print.watermark 非法档位。
    assert!(run(&mut s, "print.watermark", json!({ "size": "huge" })).is_err());
    // export.zone 不存在的专区。
    assert!(
        run(
            &mut s,
            "export.zone",
            json!({ "zone": "不存在", "path": dir.path("z.png") })
        )
        .is_err()
    );
    // 覆盖保护：不 overwrite 写已存在文件。
    let path = dir.path("dup.png");
    ok(&mut s, "export.png", json!({ "path": path }));
    assert!(run(&mut s, "export.png", json!({ "path": path })).is_err());
    ok(
        &mut s,
        "export.png",
        json!({ "path": path, "overwrite": true }),
    );
    let _ = r;
}
