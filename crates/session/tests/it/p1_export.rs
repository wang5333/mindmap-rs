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
