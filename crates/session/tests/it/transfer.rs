use crate::*;

fn note(s: &Session, topic: &str) -> Option<String> {
    field(s, topic, "notes").map(|n| n["plain"]["content"].as_str().unwrap().to_string())
}

/// 一张画布的 (深度, 标题, 备注)，按先序。用来比较导出再导入后的树。
fn snapshot(s: &mut Session, sheet: usize) -> Vec<(u64, String, Option<String>)> {
    let rows = ok(s, "doc.outline", json!({ "sheet": sheet }));
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let id = row["id"].as_str().unwrap();
            (
                row["depth"].as_u64().unwrap(),
                row["title"].as_str().unwrap_or("").to_string(),
                note(s, id),
            )
        })
        .collect()
}

fn sheets(s: &mut Session) -> usize {
    ok(s, "doc.stats", json!({}))["sheets"]
        .as_array()
        .unwrap()
        .len()
}

/// 带备注、容易和 Markdown 语法混淆的标题、超过六级标题的深链的一张画布。
fn tricky() -> Session {
    let mut s = Session::blank_seeded(11);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "计划" }),
    );
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": r, "text": "总说明\n\n- 不是列表\n# 不是标题\n1. 不是编号" }),
    );
    let a = add(&mut s, &r, "#标签开头");
    add(&mut s, &a, "反斜杠 a\\*b 和 C:\\Users");
    add(&mut s, &a, "结尾是井号#");
    let b = add(&mut s, &r, "1. 像编号");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": b, "text": "``` 不是代码块\n> 不是引用" }),
    );
    let mut parent = b;
    for level in 2..=9 {
        parent = add(&mut s, &parent, &format!("第 {level} 层"));
    }
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": parent, "text": "最深处的备注\n- 第二行" }),
    );
    add(&mut s, &r, "");
    s
}

#[test]
fn markdown_export_uses_headings_then_lists() {
    let mut s = Session::blank_seeded(3);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "根" }),
    );
    let mut parent = add(&mut s, &r, "一");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": parent, "text": "备注第一行\n第二行" }),
    );
    for title in ["二", "三", "四", "五", "六", "七"] {
        parent = add(&mut s, &parent, title);
    }
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": parent, "text": "深处备注" }),
    );
    let dir = TempDir::new("md-export");
    let path = dir.path("out.md");
    let result = ok(&mut s, "export.markdown", json!({ "path": path }));
    assert_eq!(result["topics"], 8);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "# 根\n\n## 一\n\n备注第一行\n第二行\n\n### 二\n\n#### 三\n\n##### 四\n\n###### 五\n\n- 六\n  - 七\n    深处备注\n"
    );
    // 已存在的文件不覆盖，除非明确要求。
    let err = run(&mut s, "export.markdown", json!({ "path": path })).unwrap_err();
    assert_eq!(err.code(), "bad-args");
    ok(
        &mut s,
        "export.markdown",
        json!({ "path": path, "overwrite": true }),
    );
}

#[test]
fn opml_export_escapes_attributes_and_nests_outlines() {
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "A & \"B\" <C>" }),
    );
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": r, "text": "行一\n行二" }),
    );
    let c = add(&mut s, &r, "子");
    add(&mut s, &c, "孙");
    ok(
        &mut s,
        "sheet.rename",
        json!({ "sheet": 0, "title": "画布 & 名" }),
    );
    let dir = TempDir::new("opml-export");
    let path = dir.path("out.opml");
    let result = ok(&mut s, "export.opml", json!({ "path": path }));
    assert_eq!(result["topics"], 3);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("<title>画布 &amp; 名</title>"), "{text}");
    assert!(
        text.contains(
            "    <outline text=\"A &amp; &quot;B&quot; &lt;C&gt;\" _note=\"行一&#10;行二\">\n      <outline text=\"子\">\n        <outline text=\"孙\"/>\n      </outline>\n    </outline>\n"
        ),
        "{text}"
    );
}

#[test]
fn markdown_export_then_import_restores_titles_notes_and_structure() {
    let mut s = tricky();
    let before = snapshot(&mut s, 0);
    let dir = TempDir::new("md-roundtrip");
    let path = dir.path("计划.md");
    ok(&mut s, "export.markdown", json!({ "path": path }));
    let result = ok(&mut s, "import.markdown", json!({ "path": path }));
    assert_eq!(result["sheetIndex"], 1);
    assert_eq!(result["topics"], before.len());
    assert_eq!(snapshot(&mut s, 1), before);
    // 画布名默认取文件名。
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["sheets"][1]["title"],
        "计划"
    );
}

#[test]
fn opml_export_then_import_restores_titles_notes_and_structure() {
    let mut s = tricky();
    let before = snapshot(&mut s, 0);
    let dir = TempDir::new("opml-roundtrip");
    let path = dir.path("x.opml");
    ok(&mut s, "export.opml", json!({ "path": path }));
    ok(&mut s, "import.opml", json!({ "path": path }));
    assert_eq!(snapshot(&mut s, 1), before);
    // 画布名取 head/title，即导出时的画布名。
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["sheets"][1]["title"],
        "画布 1"
    );
}

#[test]
fn import_adds_one_sheet_that_a_single_undo_removes() {
    let mut s = tricky();
    let before = tree(&mut s, 0);
    let result = ok(
        &mut s,
        "import.markdown",
        json!({ "text": "# 甲\n## 乙\n- 丙\n  - 丁\n## 戊", "title": "导入的" }),
    );
    assert_eq!(result["topics"], 5);
    assert_eq!(sheets(&mut s), 2);
    assert_eq!(tree(&mut s, 1), "甲\n  乙\n    丙\n      丁\n  戊");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheets(&mut s), 1);
    assert_eq!(tree(&mut s, 0), before);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(tree(&mut s, 1), "甲\n  乙\n    丙\n      丁\n  戊");
    // 导入的画布能存成文件并原样读回。
    let dir = TempDir::new("import-save");
    let path = dir.path("a.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let mut reopened = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(tree(&mut reopened, 1), "甲\n  乙\n    丙\n      丁\n  戊");
}

#[test]
fn markdown_import_with_several_top_level_headings_uses_the_file_name_as_root() {
    let mut s = Session::blank_seeded(1);
    let dir = TempDir::new("md-multi");
    let path = dir.path("读书笔记.md");
    std::fs::write(&path, "开头的话\n\n# 第一章\n正文\n# 第二章\n").unwrap();
    ok(&mut s, "import.markdown", json!({ "path": path }));
    assert_eq!(tree(&mut s, 1), "读书笔记\n  第一章\n  第二章");
    let first = id(&mut s, "第一章");
    assert_eq!(note(&s, &first).as_deref(), Some("正文"));
}

const FREEMIND: &str = r##"<map version="1.0.1">
<node TEXT="中心" ID="ID_1" CREATED="1" MODIFIED="2">
  <node TEXT="分支 &amp; 一" FOLDED="true" POSITION="right" COLOR="#ff0000">
    <icon BUILTIN="idea"/>
    <node TEXT="叶子" LINK="https://example.com/a"/>
    <richcontent TYPE="NOTE"><html><head><style>p { margin: 0 }</style></head>
      <body><p>备注   第一段</p><p>第二<br/>段</p></body></html></richcontent>
  </node>
  <node>
    <richcontent TYPE="NODE"><html><body><p><b>富文本</b> 标题</p></body></html></richcontent>
    <node TEXT="本地链接" LINK="file:///tmp/x"/>
  </node>
  <arrowlink DESTINATION="ID_1"/>
</node>
</map>"##;

#[test]
fn freemind_import_converts_titles_notes_folding_and_web_links() {
    let mut s = Session::blank_seeded(2);
    let result = ok(&mut s, "import.freeMind", json!({ "text": FREEMIND }));
    assert_eq!(
        tree(&mut s, 1),
        "中心\n  分支 & 一\n    叶子\n  富文本 标题\n    本地链接"
    );
    let branch = id(&mut s, "分支 & 一");
    assert_eq!(note(&s, &branch).as_deref(), Some("备注 第一段\n第二\n段"));
    let detail = ok(&mut s, "topic.get", json!({ "topic": branch }));
    assert_eq!(detail["folded"], true);
    let leaf = id(&mut s, "叶子");
    assert_eq!(
        field(&s, &leaf, "href"),
        Some(json!("https://example.com/a"))
    );
    let local = id(&mut s, "本地链接");
    assert_eq!(field(&s, &local, "href"), None);
    // 没有转换的内容如实列出。
    // P1 #39 后 arrowlink 不再是 skipped：可解析的目标建为真实关系线（见下方断言）。
    let skipped = &result["skipped"];
    assert_eq!(skipped["icon"], 1);
    assert_eq!(skipped["@POSITION"], 1);
    assert_eq!(skipped["@COLOR"], 1);
    assert_eq!(skipped["@LINK（非网页链接）"], 1);
    // 该 fixture 的 arrowlink 指向中心主题自身（自环）：关系线不支持自环，
    // 如实计入 skipped 而不是乱建（跨主题 arrowlink 建线见 p1_edit 的 #39 测试）。
    assert_eq!(result["relationships"], 0);
    assert_eq!(skipped["arrowlink（指向自身的自环，关系线不支持）"], 1);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheets(&mut s), 1);
}

#[test]
fn broken_or_oversized_imports_are_refused_and_change_nothing() {
    let mut s = Session::blank_seeded(4);
    let before = tree(&mut s, 0);
    let deep_list: String = (0..1_200)
        .map(|i| format!("{}- 层\n", "  ".repeat(i)))
        .collect();
    let deep_opml = format!(
        "<opml version=\"2.0\"><body>{}{}</body></opml>",
        "<outline text=\"x\">".repeat(5_000),
        "</outline>".repeat(5_000)
    );
    let cases = [
        (
            "import.opml",
            "<opml><body><outline text=\"a\"></body>".to_string(),
        ),
        ("import.opml", "<rss></rss>".to_string()),
        ("import.opml", deep_opml),
        (
            "import.freeMind",
            "<map><node TEXT=\"a\"></map>".to_string(),
        ),
        ("import.freeMind", "<opml/>".to_string()),
        ("import.markdown", deep_list),
        (
            "import.markdown",
            "x".repeat(mm_import::MAX_INPUT_BYTES + 1),
        ),
        (
            "import.opml",
            "<!DOCTYPE x [<!ENTITY a \"aaaa\">]><opml><body/></opml>".to_string(),
        ),
    ];
    for (command, text) in cases {
        let err = run(&mut s, command, json!({ "text": text })).unwrap_err();
        assert_eq!(err.code(), "import-failed", "{command}：{err}");
    }
    assert_eq!(sheets(&mut s), 1);
    assert_eq!(tree(&mut s, 0), before);
    assert!(run(&mut s, "edit.undo", json!({})).is_err());

    // 文件和内容必须二选一。
    let err = run(&mut s, "import.markdown", json!({})).unwrap_err();
    assert_eq!(err.code(), "bad-args");
    let err = run(
        &mut s,
        "import.markdown",
        json!({ "text": "# a", "path": "/nonexistent.md" }),
    )
    .unwrap_err();
    assert_eq!(err.code(), "bad-args");
}
