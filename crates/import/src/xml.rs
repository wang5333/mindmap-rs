//! 两种 XML 格式（OPML、FreeMind）共用的工具。

use crate::ImportError;
use roxmltree::{Document, Node, ParsingOptions};

/// XML 节点数上限（元素、文字、注释都算）。输入大小已有上限，这里再限制一次内存。
const MAX_XML_NODES: u32 = 2_000_000;

/// 解析 XML。不接受 DTD，避免实体展开攻击。
pub(crate) fn document(text: &str) -> Result<Document<'_>, ImportError> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_XML_NODES,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|e| ImportError::Xml(e.to_string()))
}

/// 元素的本地名（不带命名空间前缀）。
pub(crate) fn name<'a>(node: &Node<'a, '_>) -> &'a str {
    node.tag_name().name()
}

/// 会让文字换行的 HTML 元素。
const BLOCKS: [&str; 16] = [
    "p",
    "div",
    "li",
    "ul",
    "ol",
    "tr",
    "table",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "blockquote",
    "body",
];

/// 不输出文字的 HTML 元素。
const HIDDEN: [&str; 4] = ["head", "style", "script", "title"];

/// 把一段 HTML（XHTML）转成纯文本：连续空白合并成一个空格，`<br>` 和块级元素换行，
/// 每行去掉首尾空白，首尾空行去掉。显式栈，不递归。
pub(crate) fn html_text(root: Node<'_, '_>) -> String {
    enum Step<'a, 'input> {
        Enter(Node<'a, 'input>),
        Leave(&'a str),
    }
    let mut lines: Vec<String> = vec![String::new()];
    let mut hidden = 0usize;
    let mut stack = vec![Step::Enter(root)];
    let new_line = |lines: &mut Vec<String>| {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
    };
    while let Some(step) = stack.pop() {
        match step {
            Step::Enter(node) if node.is_element() => {
                let tag = name(&node);
                let lower = tag.to_ascii_lowercase();
                if HIDDEN.contains(&lower.as_str()) {
                    hidden += 1;
                }
                if lower == "br" && hidden == 0 {
                    lines.push(String::new());
                }
                if BLOCKS.contains(&lower.as_str()) && hidden == 0 {
                    new_line(&mut lines);
                }
                stack.push(Step::Leave(tag));
                let children: Vec<Node<'_, '_>> = node.children().collect();
                stack.extend(children.into_iter().rev().map(Step::Enter));
            }
            Step::Enter(node) => {
                if hidden == 0
                    && node.is_text()
                    && let (Some(text), Some(line)) = (node.text(), lines.last_mut())
                {
                    for (i, word) in text.split_whitespace().enumerate() {
                        let starts_with_space = text.starts_with(char::is_whitespace);
                        if (i > 0 || starts_with_space) && !line.is_empty() && !line.ends_with(' ')
                        {
                            line.push(' ');
                        }
                        line.push_str(word);
                    }
                    if text.ends_with(char::is_whitespace) && !line.is_empty() {
                        line.push(' ');
                    }
                }
            }
            Step::Leave(tag) => {
                let lower = tag.to_ascii_lowercase();
                if HIDDEN.contains(&lower.as_str()) {
                    hidden = hidden.saturating_sub(1);
                } else if BLOCKS.contains(&lower.as_str()) && hidden == 0 {
                    new_line(&mut lines);
                }
            }
        }
    }
    let lines: Vec<&str> = lines.iter().map(|l| l.trim()).collect();
    let start = lines.iter().position(|l| !l.is_empty());
    let end = lines.iter().rposition(|l| !l.is_empty());
    match (start, end) {
        (Some(start), Some(end)) => lines[start..=end].join("\n"),
        _ => String::new(),
    }
}
