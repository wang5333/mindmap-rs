//! P1 攻坚并行批次测试模块（p1_elements）：笔记与任务体系。
//! 各工作代理在此文件中追加真实行为测试，勿删除既有测试。

use crate::*;

/// 从 zip 字节流中取出指定条目的字节（STORED 不压缩格式，测试自用）。
fn zip_entry(bytes: &[u8], want: &str) -> Option<Vec<u8>> {
    let mut pos = 0usize;
    while pos + 30 <= bytes.len() {
        let sig = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?);
        if sig != 0x0403_4b50 {
            break;
        }
        let method = u16::from_le_bytes(bytes[pos + 8..pos + 10].try_into().ok()?);
        let size = u32::from_le_bytes(bytes[pos + 18..pos + 22].try_into().ok()?) as usize;
        let name_len = u16::from_le_bytes(bytes[pos + 26..pos + 28].try_into().ok()?) as usize;
        let extra_len = u16::from_le_bytes(bytes[pos + 28..pos + 30].try_into().ok()?) as usize;
        let name_start = pos + 30;
        let name_end = name_start + name_len;
        if name_end > bytes.len() {
            break;
        }
        let name = std::str::from_utf8(&bytes[name_start..name_end]).ok()?;
        let data_start = name_end + extra_len;
        let data_end = data_start + size;
        if data_end > bytes.len() {
            break;
        }
        if name == want {
            let raw = &bytes[data_start..data_end];
            return Some(match method {
                0 => raw.to_vec(),
                8 => inflate(raw),
                other => panic!("不支持的压缩方式 {other}"),
            });
        }
        pos = data_end;
    }
    None
}

/// 最小 zlib/deflate 解压（仅覆盖 zip 里常见的定长/动态 Huffman 块，测试自用）。
fn inflate(raw: &[u8]) -> Vec<u8> {
    // 跳过 zlib 头（2 字节）或裸 deflate。zip 的 method 8 是裸 deflate。
    struct Bits<'a> {
        data: &'a [u8],
        pos: usize,
        bit: u32,
    }
    impl Bits<'_> {
        fn take(&mut self, n: u32) -> u32 {
            let mut v = 0u32;
            for i in 0..n {
                let byte = self.data.get(self.pos).copied().unwrap_or(0);
                let b = u32::from(byte >> (self.bit % 8) & 1);
                v |= b << i;
                self.bit += 1;
                if self.bit.is_multiple_of(8) {
                    self.pos += 1;
                    self.bit = 0;
                }
            }
            v
        }
    }
    fn rev(mut code: u32, len: u32) -> u32 {
        let mut out = 0u32;
        for _ in 0..len {
            out = (out << 1) | (code & 1);
            code >>= 1;
        }
        out
    }
    fn build_table(lengths: &[u8]) -> Vec<(u32, u32, u32)> {
        // 返回 (位翻转后的编码, 长度, 符号)
        let max_len = lengths.iter().copied().max().unwrap_or(0) as u32;
        let mut table = Vec::new();
        let mut code = 0u32;
        let mut bl_count: Vec<u32> = vec![0; (max_len + 1) as usize];
        for &l in lengths {
            if l > 0 {
                bl_count[l as usize] += 1;
            }
        }
        let mut next_code: Vec<u32> = vec![0; (max_len + 2) as usize];
        for bits in 1..=max_len as usize {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let len = l as u32;
                let c = next_code[len as usize];
                next_code[len as usize] += 1;
                table.push((rev(c, len), len, sym as u32));
            }
        }
        table
    }
    fn read_sym(bits: &mut Bits, table: &[(u32, u32, u32)]) -> u32 {
        let mut code = 0u32;
        let mut len = 0u32;
        loop {
            code |= bits.take(1) << len;
            len += 1;
            if len > 15 {
                panic!("deflate 编码超长");
            }
            if let Some(&(_, _, sym)) = table.iter().find(|&&(c, l, _)| l == len && c == code) {
                return sym;
            }
        }
    }

    let mut bits = Bits {
        data: raw,
        pos: 0,
        bit: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.take(1);
        let btype = bits.take(2);
        match btype {
            0 => {
                // 存储块：对齐到字节边界
                if !bits.bit.is_multiple_of(8) {
                    bits.pos += 1;
                    bits.bit = 0;
                }
                let len = u16::from_le_bytes([
                    bits.data.get(bits.pos).copied().unwrap_or(0),
                    bits.data.get(bits.pos + 1).copied().unwrap_or(0),
                ]) as usize;
                let start = bits.pos + 4;
                out.extend_from_slice(&bits.data[start..start + len]);
                bits.pos = start + len;
                bits.bit = 0;
            }
            1 | 2 => {
                let (lit_len, dist_len) = if btype == 1 {
                    let mut lit = vec![0u8; 288];
                    for (i, item) in lit.iter_mut().enumerate() {
                        *item = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    (lit, vec![5u8; 30])
                } else {
                    let hlit = bits.take(5) as usize + 257;
                    let hdist = bits.take(5) as usize + 1;
                    let hclen = bits.take(4) as usize + 4;
                    const ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut cl = vec![0u8; 19];
                    for &idx in ORDER.iter().take(hclen) {
                        cl[idx] = bits.take(3) as u8;
                    }
                    let cl_table = build_table(&cl);
                    let mut lens = vec![0u8; hlit + hdist];
                    let mut i = 0usize;
                    while i < hlit + hdist {
                        let sym = read_sym(&mut bits, &cl_table);
                        match sym {
                            0..=15 => {
                                lens[i] = sym as u8;
                                i += 1;
                            }
                            16 => {
                                let rep = bits.take(2) as usize + 3;
                                let prev = lens[i - 1];
                                for _ in 0..rep {
                                    lens[i] = prev;
                                    i += 1;
                                }
                            }
                            17 => {
                                let rep = bits.take(3) as usize + 3;
                                i += rep;
                            }
                            _ => {
                                let rep = bits.take(7) as usize + 11;
                                i += rep;
                            }
                        }
                    }
                    (lens[..hlit].to_vec(), lens[hlit..].to_vec())
                };
                let lit_table = build_table(&lit_len);
                let dist_table = build_table(&dist_len);
                const LEN_BASE: [u32; 29] = [
                    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67,
                    83, 99, 115, 131, 163, 195, 227, 258,
                ];
                const LEN_EXT: [u32; 29] = [
                    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5,
                    5, 5, 0,
                ];
                const DIST_BASE: [u32; 30] = [
                    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769,
                    1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
                ];
                const DIST_EXT: [u32; 30] = [
                    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11,
                    11, 12, 12, 13, 13,
                ];
                loop {
                    let sym = read_sym(&mut bits, &lit_table);
                    match sym {
                        0..=255 => out.push(sym as u8),
                        256 => break,
                        _ => {
                            let idx = (sym - 257) as usize;
                            let len = LEN_BASE[idx] + bits.take(LEN_EXT[idx]);
                            let dsym = read_sym(&mut bits, &dist_table) as usize;
                            let dist = (DIST_BASE[dsym] + bits.take(DIST_EXT[dsym])) as usize;
                            let start = out.len() - dist;
                            for k in 0..len as usize {
                                let b = out[start + k];
                                out.push(b);
                            }
                        }
                    }
                }
            }
            _ => panic!("deflate 保留块类型"),
        }
        if last == 1 {
            break;
        }
    }
    out
}

/// 保存会话到临时文件并读回 content.json 字符串。
fn saved_content_json(s: &mut Session, dir: &TempDir, name: &str) -> String {
    let path = dir.path(name);
    ok(s, "file.saveAs", json!({ "path": path }));
    let bytes = std::fs::read(&path).unwrap();
    String::from_utf8(zip_entry(&bytes, "content.json").unwrap()).unwrap()
}

// ---- A 批 · 笔记（#218 insert.note / #219 note.edit / #221 note.displayAll）----

#[test]
fn p1_insert_note_rich_html_roundtrips_through_xmind_package() {
    let dir = TempDir::new("p1-note-rich");
    let mut s = Session::blank_seeded(8101);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "载体");

    // 富文本插入：realHTML 保留合法标签、plain 抽出纯文本、ops 原样保留
    let res = ok(
        &mut s,
        "insert.note",
        json!({
            "topic": t,
            "html": "<p>第一段 <b>加粗</b> <a href=\"https://example.com\">链接</a></p><p>第二段 <script>alert(1)</script>结束</p>"
        }),
    );
    assert_eq!(res["plain"], "第一段 加粗 链接\n第二段 结束");
    let notes = field(&s, &t, "notes").unwrap();
    let html = notes["realHTML"]["content"].as_str().unwrap();
    assert!(html.contains("<b>加粗</b>"), "保留加粗标签：{html}");
    assert!(
        html.contains(r#"<a href="https://example.com">"#),
        "保留安全链接：{html}"
    );
    assert!(!html.contains("script"), "脚本标签被剥掉：{html}");
    assert_eq!(notes["plain"]["content"], "第一段 加粗 链接\n第二段 结束");
    assert!(notes.get("ops").is_some(), "同步生成 ops 增量");

    // 真实 .xmind 包往返：写出 → 读回 → 逐字段断言
    let content = saved_content_json(&mut s, &dir, "rich.xmind");
    assert!(
        content.contains("realHTML"),
        "包内 content.json 含 realHTML：{content}"
    );
    assert!(
        content.contains("&lt;script&gt;") || !content.contains("<script>"),
        "包内不得含未转义脚本：{content}"
    );
    let reopened = Session::open(std::path::Path::new(&dir.path("rich.xmind"))).unwrap();
    let back = field(&reopened, &t, "notes").unwrap();
    assert_eq!(
        back["realHTML"]["content"], notes["realHTML"]["content"],
        "realHTML 逐字节往返"
    );
    assert_eq!(back["plain"]["content"], "第一段 加粗 链接\n第二段 结束");
    assert!(back.get("ops").is_some(), "ops 随包往返");

    // 撤销还原：撤销后笔记消失，重做恢复
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "notes").is_none(), "撤销后无笔记");
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        field(&s, &t, "notes").unwrap()["plain"]["content"],
        "第一段 加粗 链接\n第二段 结束"
    );
}

#[test]
fn p1_insert_note_html_preserves_existing_ops_and_unknown_keys() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","notes":{"plain":{"content":"旧"},"ops":{"ops":[{"insert":"旧"}]},
            "html":{"content":{"paragraphs":[{"text":"旧"}]}},"customKeep":{"x":1}}}"#,
    );
    let res = ok(
        &mut s,
        "insert.note",
        json!({ "topic": "r", "html": "<ul><li>甲</li><li>乙</li></ul>" }),
    );
    assert_eq!(res["plain"], "甲\n乙");
    let notes = field(&s, "r", "notes").unwrap();
    assert_eq!(
        notes["ops"]["ops"],
        json!([{ "insert": "旧" }]),
        "ops 原样保留不覆写"
    );
    assert!(notes["html"].is_object(), "旧版 html 原样保留");
    assert_eq!(notes["customKeep"], json!({ "x": 1 }), "未知键保留");
    assert!(
        notes["realHTML"]["content"]
            .as_str()
            .unwrap()
            .contains("<ul>")
    );
}

#[test]
fn p1_insert_note_rejects_bad_html_and_respects_discard_formatting() {
    let mut s = Session::blank_seeded(8102);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "校验");

    // html 与 text 互斥
    assert!(
        run(
            &mut s,
            "insert.note",
            json!({ "topic": t, "text": "a", "html": "<p>b</p>" })
        )
        .is_err()
    );
    // 超大输入拒绝（64KiB 上限）
    let huge = format!("<p>{}</p>", "x".repeat(70 * 1024));
    assert!(run(&mut s, "insert.note", json!({ "topic": t, "html": huge })).is_err());
    // 剥光后为空拒绝
    assert!(
        run(
            &mut s,
            "insert.note",
            json!({ "topic": t, "html": "<script>alert(1)</script>" })
        )
        .is_err()
    );
    // 纯文本写入已有富文本笔记仍需 discardFormatting
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": t, "html": "<p>富</p>" }),
    );
    assert!(run(&mut s, "insert.note", json!({ "topic": t, "text": "纯" })).is_err());
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": t, "text": "纯", "discardFormatting": true }),
    );
    assert_eq!(
        field(&s, &t, "notes").unwrap(),
        json!({ "plain": { "content": "纯" } }),
        "确认丢格式后只剩纯文本"
    );
}

#[test]
fn p1_note_edit_html_display_and_undo_restores_exact_state() {
    let mut s = Session::blank_seeded(8103);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "编辑目标");

    ok(
        &mut s,
        "insert.note",
        json!({ "topic": t, "html": "<p>初稿 <i>斜体</i></p>" }),
    );
    // 编辑 html：realHTML 更新、plain 同步、undo 精确还原旧 realHTML
    let before = field(&s, &t, "notes").unwrap();
    ok(
        &mut s,
        "note.edit",
        json!({ "topic": t, "html": "<p>修订 <u>下划线</u></p>" }),
    );
    let after = field(&s, &t, "notes").unwrap();
    assert!(
        after["realHTML"]["content"]
            .as_str()
            .unwrap()
            .contains("<u>下划线</u>")
    );
    assert_eq!(after["plain"]["content"], "修订 下划线");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &t, "notes").unwrap(),
        before,
        "撤销后笔记逐字节还原"
    );
    ok(&mut s, "edit.redo", json!({}));

    // 显示状态切换可撤销
    ok(
        &mut s,
        "note.edit",
        json!({ "topic": t, "display": "block" }),
    );
    assert_eq!(field(&s, &t, "notesDisplay"), Some(json!("block")));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &t, "notesDisplay"), None);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(field(&s, &t, "notesDisplay"), Some(json!("block")));

    // 删除笔记可撤销
    ok(&mut s, "note.edit", json!({ "topic": t, "remove": true }));
    assert!(field(&s, &t, "notes").is_none());
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &t, "notes").unwrap(), after);
}

#[test]
fn p1_note_display_all_sets_every_topic_and_undoes_in_one_step() {
    let mut s = Session::blank_seeded(8104);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    let c = add(&mut s, &r, "丙");
    for (topic, text) in [(&a, "笔记甲"), (&b, "笔记乙"), (&c, "笔记丙")] {
        ok(
            &mut s,
            "insert.note",
            json!({ "topic": topic, "text": text }),
        );
    }
    // 乙手动设为 icon：批量显示也要尊重——批量命令写的是 block 显式覆盖
    ok(
        &mut s,
        "note.edit",
        json!({ "topic": b, "display": "icon" }),
    );

    let res = ok(&mut s, "note.displayAll", json!({ "enabled": true }));
    assert_eq!(res["enabled"], true);
    assert_eq!(res["shown"].as_u64().unwrap(), 3, "三条笔记全部置为 block");
    for topic in [&a, &b, &c] {
        assert_eq!(
            field(&s, topic, "notesDisplay"),
            Some(json!("block")),
            "每条笔记主题都是 block"
        );
    }
    // 画布总开关也置为 block（新建主题默认显示）
    assert_eq!(
        sheet_field(&s, 0, "topicNotesDisplay"),
        Some(json!("block"))
    );

    // 关闭：移除所有主题级覆盖、画布回到缺省
    let off = ok(&mut s, "note.displayAll", json!({ "enabled": false }));
    assert_eq!(off["hidden"].as_u64().unwrap(), 3);
    for topic in [&a, &b, &c] {
        assert_eq!(field(&s, topic, "notesDisplay"), None);
    }
    assert_eq!(sheet_field(&s, 0, "topicNotesDisplay"), None);

    // 一次撤销回到批量前的状态（乙的 icon 覆盖也回来）
    ok(&mut s, "edit.undo", json!({}));
    for topic in [&a, &b, &c] {
        assert_eq!(field(&s, topic, "notesDisplay"), Some(json!("block")));
    }
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &a, "notesDisplay"), None);
    assert_eq!(
        field(&s, &b, "notesDisplay"),
        Some(json!("icon")),
        "乙的手动覆盖还原"
    );
    assert_eq!(field(&s, &c, "notesDisplay"), None);
    assert_eq!(sheet_field(&s, 0, "topicNotesDisplay"), None);
}

#[test]
fn p1_note_display_all_reports_consistent_counts() {
    let mut s = Session::blank_seeded(8105);
    let r = root(&mut s, 0);
    let with_note = add(&mut s, &r, "有笔记");
    let without_note = add(&mut s, &r, "无笔记");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": with_note, "text": "内容" }),
    );
    let res = ok(&mut s, "note.displayAll", json!({}));
    // 只有有笔记的主题被置为 block；无笔记主题不写 notesDisplay
    assert_eq!(res["shown"], 1);
    assert_eq!(field(&s, &with_note, "notesDisplay"), Some(json!("block")));
    assert_eq!(field(&s, &without_note, "notesDisplay"), None);
}

#[test]
fn p1_note_block_layout_geometry_and_svg_export() {
    let s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"n1","title":"带笔记","notes":{"plain":{"content":"第一行说明\n第二行说明"}},"notesDisplay":"block"},
            {"id":"n2","title":"图标笔记","notes":{"plain":{"content":"只显示图标"}}}
        ]}}"#,
    );
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    let key1 = s.doc().find("n1").unwrap();
    let key2 = s.doc().find("n2").unwrap();
    let node1 = layout.nodes.iter().find(|n| n.topic == key1).unwrap();
    let note = node1.note.as_ref().expect("block 模式应输出笔记几何");
    assert_eq!(note.lines.len(), 2, "两行笔记文本");
    assert!(note.rect.y >= node1.rect.h, "笔记卡片在主题盒子下方");
    assert!(note.rect.w > 0.0 && note.rect.h > 0.0);

    let node2 = layout.nodes.iter().find(|n| n.topic == key2).unwrap();
    assert!(node2.note.is_none(), "icon 模式不输出笔记内容几何");
    assert!(
        node2.markers.iter().any(|m| m.id == "mm-note"),
        "icon 模式输出笔记图标标记"
    );

    // SVG 导出真实元素：笔记卡片矩形与两行文本
    let svg = mm_export::svg(s.doc(), &layout);
    assert!(svg.contains("class=\"note-card\""), "SVG 含笔记卡片元素");
    assert!(svg.contains("第一行说明"), "SVG 含第一行笔记文本");
    assert!(svg.contains("第二行说明"), "SVG 含第二行笔记文本");
    assert!(svg.contains("class=\"note-icon\""), "SVG 含笔记图标");
}
