//! OPML 2.0 导出。
//!
//! 写法（本软件自定，未经原版确认）：
//! - `head/title` 是画布名，`body` 下唯一的顶层 `outline` 是中心主题；
//! - 主题标题写在 `text` 属性，备注的纯文本写在 `_note` 属性（一些大纲软件通用的
//!   扩展写法，不在 OPML 规范里）；只有富文本的备注不导出；
//! - 折叠的分支照样导出，折叠状态不写；非普通子主题不导出；
//! - XML 1.0 不允许的控制字符换成 U+FFFD。

use crate::tree::{Event, TextExport, walk};
use mm_model::{Document, TopicKey};

pub fn opml(doc: &Document, root: TopicKey, title: &str) -> TextExport {
    let mut stats = TextExport::default();
    let mut out =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n");
    out.push_str("  <head>\n    <title>");
    out.push_str(&escape(title));
    out.push_str("</title>\n  </head>\n  <body>\n");
    walk(doc, root, &mut stats, |event| match event {
        Event::Enter(topic, depth, note) => {
            out.push_str(&"  ".repeat(depth + 2));
            out.push_str("<outline text=\"");
            out.push_str(&escape(topic.title_str()));
            out.push('"');
            if let Some(note) = note {
                out.push_str(" _note=\"");
                out.push_str(&escape(note));
                out.push('"');
            }
            out.push_str(if topic.children().is_empty() {
                "/>\n"
            } else {
                ">\n"
            });
        }
        Event::Leave(depth) => {
            out.push_str(&"  ".repeat(depth + 2));
            out.push_str("</outline>\n");
        }
    });
    out.push_str("  </body>\n</opml>\n");
    stats.text = out;
    stats
}

/// 转义成可以放进属性值和元素内容的文字。换行、回车、制表符写成字符引用，
/// 否则读的一方做属性值规范化时会把它们变成空格。
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}
