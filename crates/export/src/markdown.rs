//! Markdown 导出。
//!
//! 写法（本软件自定，未经原版确认）：
//! - 中心主题是一级标题，往下每层加一级，到第 5 层（六级标题）为止；
//!   更深的主题写成列表，每深一层缩进两个空格；
//! - 备注的纯文本写在主题下面；只有富文本的备注不导出（见 [`TextExport`]）；
//! - 折叠的分支照样导出；自由主题、概要、标注等非普通子主题不导出；
//! - 标题里的换行换成空格；会被误认成 Markdown 语法的字符用反斜杠转义，
//!   `mm-import` 的 Markdown 导入会把它们还原；
//! - 标签、标记、链接、图片等不导出。

use crate::tree::{Event, TextExport, walk};
use mm_model::{Document, TopicKey};

/// 写成标题的最深一层。中心主题为第 0 层，对应一级标题。
const DEEPEST_HEADING: usize = 5;

pub fn markdown(doc: &Document, root: TopicKey) -> TextExport {
    let mut stats = TextExport::default();
    let mut out = String::new();
    walk(doc, root, &mut stats, |event| {
        let Event::Enter(topic, depth, note) = event else {
            return;
        };
        let title = escape_inline(&topic.title_str().replace(['\r', '\n'], " "));
        if depth <= DEEPEST_HEADING {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&"#".repeat(depth + 1));
            if !title.is_empty() {
                out.push(' ');
                out.push_str(&escape_heading_end(&title));
            }
            out.push('\n');
            if let Some(note) = note {
                out.push('\n');
                for line in note.lines() {
                    out.push_str(&escape_block_start(line));
                    out.push('\n');
                }
            }
        } else {
            let indent = "  ".repeat(depth - DEEPEST_HEADING - 1);
            if depth == DEEPEST_HEADING + 1 && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&indent);
            out.push('-');
            if !title.is_empty() {
                out.push(' ');
                out.push_str(&title);
            }
            out.push('\n');
            if let Some(note) = note {
                for line in note.lines() {
                    let line = escape_block_start(line);
                    if !line.is_empty() {
                        out.push_str(&indent);
                        out.push_str("  ");
                        out.push_str(&line);
                    }
                    out.push('\n');
                }
            }
        }
    });
    stats.text = out;
    stats
}

/// 反斜杠后面跟着 ASCII 标点时，反斜杠本身要转义，否则导入时会被当作转义符吃掉。
fn escape_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            out.push('\\');
        }
    }
    out
}

/// 标题末尾的 `#` 会被当成收尾序列去掉，转义最后一个。
fn escape_heading_end(title: &str) -> String {
    match title.strip_suffix('#') {
        Some(head) => format!("{head}\\#"),
        None => title.to_string(),
    }
}

/// 备注的一行：去掉行首空白，转义行内的反斜杠，行首若像标题、列表、引用、
/// 代码块围栏、分隔线、表格，就在那个字符前加反斜杠。
fn escape_block_start(line: &str) -> String {
    let line = escape_inline(line.trim_start());
    let first = line.chars().next();
    match first {
        Some('#' | '>' | '-' | '+' | '*' | '=' | '_' | '`' | '~' | '|') => format!("\\{line}"),
        Some('0'..='9') => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            match line.as_bytes().get(digits) {
                Some(b'.' | b')') => format!("{}\\{}", &line[..digits], &line[digits..]),
                _ => line,
            }
        }
        _ => line,
    }
}
