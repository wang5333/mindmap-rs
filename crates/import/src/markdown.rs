//! Markdown 导入。
//!
//! 规则（本软件自定，未经原版确认）：
//! - `#` 到 `######` 标题按级别成为主题：每个标题挂在它前面最近的、级别更高的标题下；
//! - 列表项（`-`、`*`、`+`、`1.`、`1)`）挂在前面最近的标题下，按缩进嵌套；
//! - 其他文字（段落、引用、代码块等）原样成为前一个主题的备注，行首空白不保留；
//!   出现在第一个标题之前的文字成为中心主题的备注；
//! - 只有一个顶层主题时它就是中心主题，否则用文件名作中心主题；
//! - 反斜杠转义（`\#`、`\*` 等）还原成字符本身，行内格式（粗体、链接等）不解释、原样保留；
//! - 分隔线忽略；不支持用 `===`、`---` 下划线写的标题，它们会当作文字。

use crate::{Builder, ImportError, Outline, decode};

pub fn parse(bytes: &[u8], fallback_title: &str) -> Result<Outline, ImportError> {
    let text = decode(bytes)?;
    let mut b = Builder::new();
    // (标题级别, 主题序号)，最底下是虚拟中心主题。
    let mut headings: Vec<(usize, usize)> = vec![(0, 0)];
    // (缩进列数, 主题序号)
    let mut list: Vec<(usize, usize)> = Vec::new();
    let mut current = 0usize;
    // 代码块的围栏字符和长度。
    let mut fence: Option<(char, usize)> = None;

    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let (indent, rest) = split_indent(line);

        if let Some((ch, len)) = fence {
            b.note_line(current, line.to_string());
            let run = rest.chars().take_while(|&c| c == ch).count();
            if run >= len && rest[run * ch.len_utf8()..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if rest.is_empty() {
            b.note_line(current, String::new());
            continue;
        }
        if let Some(open) = fence_open(rest) {
            fence = Some(open);
            b.note_line(current, rest.to_string());
            continue;
        }
        if indent < 4
            && let Some((level, content)) = heading(rest)
        {
            while headings.last().is_some_and(|&(l, _)| l >= level) {
                headings.pop();
            }
            let parent = headings.last().map_or(0, |&(_, i)| i);
            current = b.push(parent, unescape(content))?;
            headings.push((level, current));
            list.clear();
            continue;
        }
        if indent < 4 && thematic_break(rest) {
            b.skip("分隔线");
            continue;
        }
        if let Some(content) = list_item(rest) {
            while list.last().is_some_and(|&(i, _)| i >= indent) {
                list.pop();
            }
            let parent = list
                .last()
                .or(headings.last())
                .map_or(0, |&(_, index)| index);
            current = b.push(parent, unescape(content))?;
            list.push((indent, current));
            continue;
        }
        b.note_line(current, unescape(rest));
    }
    Ok(b.finish(None, fallback_title))
}

/// 行首缩进的列数（制表符按 4 列）和去掉缩进后的内容。
fn split_indent(line: &str) -> (usize, &str) {
    let mut columns = 0;
    for (i, c) in line.char_indices() {
        match c {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => return (columns, &line[i..]),
        }
    }
    (columns, "")
}

fn fence_open(rest: &str) -> Option<(char, usize)> {
    let ch = rest.chars().next().filter(|&c| c == '`' || c == '~')?;
    let len = rest.chars().take_while(|&c| c == ch).count();
    (len >= 3).then_some((ch, len))
}

/// ATX 标题：级别和去掉收尾 `#` 序列后的内容。
fn heading(rest: &str) -> Option<(usize, &str)> {
    let level = rest.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let after = &rest[level..];
    if !(after.is_empty() || after.starts_with(' ') || after.starts_with('\t')) {
        return None;
    }
    let mut content = after.trim();
    // 收尾的 `#` 序列前面必须是空白（或整行都是 `#`），转义的 `\#` 不算。
    let trimmed = content.trim_end_matches('#');
    if trimmed.len() < content.len() && (trimmed.is_empty() || trimmed.ends_with([' ', '\t'])) {
        content = trimmed.trim_end();
    }
    Some((level, content))
}

fn thematic_break(rest: &str) -> bool {
    let Some(ch) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    let mut count = 0;
    for c in rest.chars() {
        if c == ch {
            count += 1;
        } else if c != ' ' && c != '\t' {
            return false;
        }
    }
    count >= 3
}

/// 列表项标记之后的内容。
fn list_item(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    let marker_len = match bytes.first()? {
        b'-' | b'*' | b'+' => 1,
        b'0'..=b'9' => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    let after = &rest[marker_len..];
    if after.is_empty() {
        Some("")
    } else if after.starts_with(' ') || after.starts_with('\t') {
        Some(after.trim_start())
    } else {
        None
    }
}

/// 把 `\` 加 ASCII 标点还原成标点本身，其余原样保留。
pub(crate) fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&next) = chars.peek()
            && next.is_ascii_punctuation()
        {
            out.push(next);
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}
