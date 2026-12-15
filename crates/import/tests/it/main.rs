#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_import::{ImportError, MAX_DEPTH, MAX_TOPICS, Outline, freemind, markdown, opml};

/// 缩进文本形式的树：每层两个空格。
fn tree(outline: &Outline) -> String {
    outline
        .nodes
        .iter()
        .map(|n| format!("{}{}", "  ".repeat(n.depth), n.title))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn markdown_nesting_follows_heading_levels_and_list_indentation() {
    let text = "# 根 ##\r\n### 跳级\r\n## 二\r\n* 甲\r\n\t+ 乙\r\n      1) 丙\r\n  2. 丁\r\n- 戊\r\n***\r\n## 三 \\#\r\n";
    let outline = markdown(text.as_bytes(), "备用").unwrap();
    assert_eq!(
        tree(&outline),
        "根\n  跳级\n  二\n    甲\n      乙\n        丙\n      丁\n    戊\n  三 #"
    );
    assert_eq!(outline.skipped.get("分隔线"), Some(&1));
    // 父主题总排在子主题前面。
    for (i, node) in outline.nodes.iter().enumerate() {
        assert!(node.parent.is_none_or(|p| p < i));
    }
}

#[test]
fn markdown_text_becomes_notes_and_code_fences_are_kept_verbatim() {
    let text = "\u{feff}前言\n\n# 根\n\n第一段\n\n第二段\n```\n# 代码里的井号\n- 代码里的横线\n```\n- 项\n  项的备注 \\*星号\\*\n";
    let outline = markdown(text.as_bytes(), "备用").unwrap();
    // 第一个标题前有文字，中心主题用备用标题，那段文字是它的备注。
    assert_eq!(tree(&outline), "备用\n  根\n    项");
    assert_eq!(outline.nodes[0].note.as_deref(), Some("前言"));
    assert_eq!(
        outline.nodes[1].note.as_deref(),
        Some("第一段\n\n第二段\n```\n# 代码里的井号\n- 代码里的横线\n```")
    );
    assert_eq!(outline.nodes[2].note.as_deref(), Some("项的备注 *星号*"));
}

#[test]
fn markdown_without_structure_is_a_single_root_with_a_note() {
    let outline = markdown("只是一段话\n第二行".as_bytes(), "文件名").unwrap();
    assert_eq!(tree(&outline), "文件名");
    assert_eq!(outline.nodes[0].note.as_deref(), Some("只是一段话\n第二行"));
    let empty = markdown(b"", "空").unwrap();
    assert_eq!(tree(&empty), "空");
}

#[test]
fn limits_are_reported_as_errors() {
    let deep: String = (0..=MAX_DEPTH + 1)
        .map(|i| format!("{}- x\n", " ".repeat(i)))
        .collect();
    assert_eq!(
        markdown(deep.as_bytes(), "x"),
        Err(ImportError::TooDeep { limit: MAX_DEPTH })
    );
    let many = "- x\n".repeat(MAX_TOPICS + 1);
    assert_eq!(
        markdown(many.as_bytes(), "x"),
        Err(ImportError::TooManyTopics { limit: MAX_TOPICS })
    );
    assert_eq!(
        markdown(&[0xff, 0xfe, 0x00], "x"),
        Err(ImportError::NotUtf8)
    );
}

#[test]
fn very_deep_xml_is_refused_without_overflowing_the_stack() {
    let depth = 200_000;
    let text = format!(
        "<opml version=\"2.0\"><body>{}{}</body></opml>",
        "<outline text=\"x\">".repeat(depth),
        "</outline>".repeat(depth)
    );
    assert!(opml(text.as_bytes(), "x").is_err());
    let text = format!(
        "<map>{}{}</map>",
        "<node TEXT=\"x\">".repeat(depth),
        "</node>".repeat(depth)
    );
    assert!(freemind(text.as_bytes(), "x").is_err());
}

#[test]
fn opml_reads_text_notes_links_and_counts_the_rest() {
    let text = r#"<?xml version="1.0"?>
<opml version="2.0">
  <head><title> 标题 </title><expansionState>1</expansionState></head>
  <body>
    <outline text="一" _note="第一行&#10;第二行" created="x">
      <outline title="只有 title"/>
      <outline type="link" text="链接" url="https://example.com"/>
    </outline>
    <outline text="二"/>
    <foo/>
  </body>
</opml>"#;
    let outline = opml(text.as_bytes(), "备用").unwrap();
    // 两个顶层条目：中心主题用 head/title。
    assert_eq!(tree(&outline), "标题\n  一\n    只有 title\n    链接\n  二");
    assert_eq!(outline.title.as_deref(), Some("标题"));
    assert_eq!(outline.nodes[1].note.as_deref(), Some("第一行\n第二行"));
    assert_eq!(
        outline.nodes[3].link.as_deref(),
        Some("https://example.com")
    );
    assert_eq!(outline.skipped.get("@created"), Some(&1));
    assert_eq!(outline.skipped.get("@type"), Some(&1));
    assert_eq!(outline.skipped.get("foo"), Some(&1));
    assert!(matches!(
        opml(b"<opml version=\"2.0\"><head/></opml>", "x"),
        Err(ImportError::Malformed(_))
    ));
}

#[test]
fn freemind_with_only_a_root_node_keeps_it_as_the_root() {
    let outline = freemind(
        br#"<map version="1.0.1"><node TEXT="&#x4e2d;&#10;&#x5fc3;" FOLDED="true"/></map>"#,
        "x",
    )
    .unwrap();
    assert_eq!(outline.nodes.len(), 1);
    assert_eq!(outline.nodes[0].title, "中\n心");
    assert!(outline.nodes[0].folded);
}
