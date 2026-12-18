//! 笔记富文本引擎命令（#218 insert.note / #219 note.edit）。
//!
//! 依据 `docs/format/02-content-json.md` §10：
//! - 笔记对象支持 `plain.content`（纯文本）与 `realHTML.content`（Trix 编辑器产生的 HTML）；
//! - 读取回退顺序 `realHTML` → `ops` → `html`（旧版结构）→ `plain`；
//! - 笔记对象里的其他键原样保留。
//!
//! 本模块实现：
//! - HTML 白名单净化（script/style 等危险标签连同内容剥掉，其他未知标签剥壳留内容），
//!   输入上限 64KiB / 512 个标签，防止畸形输入撑爆会话；
//! - `insert.note` 与 `note.edit` 统一接入富文本：html 入参写 `realHTML` 并同步抽取
//!   `plain`，同时生成单行文本的 `ops` 增量（Quill 形态，未经原版确认的最小兼容集）；
//!   已有的 `ops`/`html`（旧版）副字段原样保留，不覆写；
//! - 纯文本路径保持原有行为：已有富文本笔记必须 `discardFormatting` 确认才拍扁。

use super::elements::RICH_NOTES;
use super::fields::{Owner, field, object_field, set_field, unknown_shape};
use super::{Args, flag, required_topic, text};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

/// HTML 输入的字节上限。真实笔记远小于此，超限按畸形输入拒绝。
const HTML_MAX_BYTES: usize = 64 * 1024;
/// 标签数量上限。
const TAGS_MAX: usize = 512;

/// 原样保留的 inline 标签。
const INLINE_TAGS: &[&str] = &[
    "b", "strong", "i", "em", "u", "s", "strike", "del", "code", "a", "br", "span",
];
/// 产生换行的块级标签。
const BLOCK_TAGS: &[&str] = &[
    "p",
    "div",
    "ul",
    "ol",
    "li",
    "blockquote",
    "pre",
    "h1",
    "h2",
    "h3",
];
/// 连同内容一起剥掉的危险标签。
const SKIP_CONTENT_TAGS: &[&str] = &[
    "script", "style", "iframe", "object", "embed", "form", "head",
];

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

/// 净化结果。
pub(super) struct Sanitized {
    /// 白名单净化后的 HTML（相对输入保序，危险内容被剥掉）。
    pub html: String,
    /// 从文本内容抽取的纯文本（块级边界换成换行）。
    pub plain: String,
}

/// 净化一段富文本笔记 HTML。输入超限或净化后没有任何文本内容时报错。
///
/// 白名单之外的标签剥壳但保留内容（如 `<font>` 内的文字）；`script`/`style` 等
/// 连同内容剥掉。属性只保留 `<a href>` 的 http(s) 链接。写法为本软件自定、未经原版确认。
pub(super) fn sanitize_note_html(input: &str) -> Result<Sanitized, CommandError> {
    if input.len() > HTML_MAX_BYTES {
        return Err(CommandError::BadArgs(format!(
            "富文本笔记不能超过 {} KiB",
            HTML_MAX_BYTES / 1024
        )));
    }

    let mut html = String::with_capacity(input.len());
    let mut plain = String::new();
    // 显式栈：当前打开的白名单标签名。
    let mut open: Vec<String> = Vec::new();
    // 正在跳过内容的危险标签深度（同名嵌套按栈处理）。
    let mut skipping: Vec<String> = Vec::new();
    let mut tag_count = 0usize;
    // 每个块级元素边界是否已产出换行，避免连续块产生空行。
    let mut pending_break = false;

    let mut rest = input;
    loop {
        let Some(lt) = rest.find('<') else {
            let text = rest;
            if skipping.is_empty() {
                push_text(&mut html, &mut plain, text, &mut pending_break);
            }
            break;
        };
        if skipping.is_empty() {
            push_text(&mut html, &mut plain, &rest[..lt], &mut pending_break);
        }
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else {
            // 未闭合的尖括号按文本处理。
            if skipping.is_empty() {
                push_text(&mut html, &mut plain, rest, &mut pending_break);
            }
            break;
        };
        let inner = &rest[1..gt];
        rest = &rest[gt + 1..];
        if inner.starts_with('!') || inner.starts_with('?') {
            continue; // 注释、doctype、处理指令全部丢弃
        }
        tag_count += 1;
        if tag_count > TAGS_MAX {
            return Err(CommandError::BadArgs(format!(
                "富文本笔记的标签不能超过 {TAGS_MAX} 个"
            )));
        }

        let closing = inner.starts_with('/');
        let body = if closing { &inner[1..] } else { inner };
        let self_closing = body.ends_with('/');
        let body = body.strip_suffix('/').unwrap_or(body);
        let name_end = body
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(body.len());
        let name = body[..name_end].to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }

        if SKIP_CONTENT_TAGS.contains(&name.as_str()) {
            if closing {
                if let Some(pos) = skipping.iter().rposition(|n| n == &name) {
                    skipping.remove(pos);
                }
            } else if !self_closing {
                skipping.push(name);
            }
            continue;
        }
        if !skipping.is_empty() {
            continue;
        }

        let allowed = INLINE_TAGS.contains(&name.as_str()) || BLOCK_TAGS.contains(&name.as_str());
        if !allowed {
            // 未知标签剥壳：标签本身丢弃，内容照常流过。
            continue;
        }

        if closing {
            if let Some(pos) = open.iter().rposition(|n| n == &name) {
                // 闭合到匹配位置：中间未闭合的标签先按顺序补闭合。
                for tail in open[pos..].iter().rev() {
                    if tail != "br" {
                        html.push_str("</");
                        html.push_str(tail);
                        html.push('>');
                    }
                }
                open.truncate(pos);
                if BLOCK_TAGS.contains(&name.as_str()) {
                    queue_break(&mut plain, &mut pending_break);
                }
            }
            continue;
        }

        // 开始标签。
        let mut out_tag = String::new();
        out_tag.push('<');
        out_tag.push_str(&name);
        if name == "a"
            && let Some(href) = safe_href(body)
        {
            out_tag.push_str(" href=\"");
            out_tag.push_str(&escape_html(&href));
            out_tag.push('"');
        }
        if self_closing || name == "br" {
            out_tag.push_str("/>");
            html.push_str(&out_tag);
            if name == "br" {
                queue_break(&mut plain, &mut pending_break);
            }
            continue;
        }
        out_tag.push('>');
        html.push_str(&out_tag);
        open.push(name.clone());
        if BLOCK_TAGS.contains(&name.as_str()) && !plain.is_empty() {
            queue_break(&mut plain, &mut pending_break);
        }
    }

    // 输入结束时仍未闭合的标签按顺序补闭合，保证输出是良构片段。
    while let Some(tail) = open.pop() {
        if tail != "br" {
            html.push_str("</");
            html.push_str(&tail);
            html.push('>');
        }
    }

    let plain = plain.trim_matches('\n').trim().to_string();
    if plain.is_empty() {
        return Err(CommandError::BadArgs(
            "富文本笔记净化后没有任何文字内容；删除笔记请用 edit.removeNote".into(),
        ));
    }
    Ok(Sanitized { html, plain })
}

/// 提取 `<a>` 标签里的安全 http(s) href。
fn safe_href(tag_body: &str) -> Option<String> {
    let mut rest = tag_body;
    loop {
        let pos = rest.find("href")?;
        rest = &rest[pos + 4..];
        let rest_trim = rest.trim_start();
        let Some(eq) = rest_trim.strip_prefix('=') else {
            rest = rest_trim;
            continue;
        };
        let eq = eq.trim_start();
        let (raw, _) = if let Some(q) = eq.strip_prefix('"') {
            match q.find('"') {
                Some(end) => (&q[..end], &q[end + 1..]),
                None => (q, ""),
            }
        } else if let Some(q) = eq.strip_prefix('\'') {
            match q.find('\'') {
                Some(end) => (&q[..end], &q[end + 1..]),
                None => (q, ""),
            }
        } else {
            let end = eq
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(eq.len());
            (&eq[..end], &eq[end..])
        };
        let lower = raw.to_ascii_lowercase();
        if lower.starts_with("https://") || lower.starts_with("http://") {
            return Some(raw.to_string());
        }
        return None;
    }
}

/// 追加一段文本内容：HTML 侧转义，plain 侧原样；若有待输出的块级换行先补。
fn push_text(html: &mut String, plain: &mut String, text: &str, pending_break: &mut bool) {
    if text.is_empty() {
        return;
    }
    if *pending_break && !plain.is_empty() && !plain.ends_with('\n') {
        plain.push('\n');
    }
    *pending_break = false;
    html.push_str(&escape_html(text));
    plain.push_str(text);
}

/// 记下块级边界换行（真正输出推迟到下一段文本，避免尾部空行）。
fn queue_break(plain: &mut String, pending_break: &mut bool) {
    let _ = plain;
    *pending_break = true;
}

/// 由纯文本生成最小 `ops` 增量结构（一行一条 insert，未经原版确认）。
fn ops_for_plain(plain: &str) -> Value {
    let mut ops = Vec::new();
    let mut lines = plain.split('\n').peekable();
    while let Some(line) = lines.next() {
        let mut text = line.to_string();
        if lines.peek().is_some() {
            text.push('\n');
        }
        ops.push(json!({ "insert": text }));
    }
    json!({ "ops": ops })
}

/// 写入富文本或纯文本笔记。`html` 优先，`text` 为纯文本路径；两者互斥。
/// 返回写入后的笔记对象副本。
fn write_note_rich(
    session: &mut Session,
    key: TopicKey,
    args: &Args,
) -> Result<(Map<String, Value>, String, bool), CommandError> {
    let owner = Owner::Topic(key);
    let html_input = text(args, "html");
    let text_input = text(args, "text");
    if html_input.is_some() && text_input.is_some() {
        return Err(CommandError::BadArgs(
            "html 和 text 不能同时提供；富文本用 html，纯文本用 text".into(),
        ));
    }
    let mut notes = object_field(session, owner, "notes")?.unwrap_or_default();

    if let Some(html_raw) = html_input {
        let clean = sanitize_note_html(html_raw)?;
        // plain 对象的其他键（如 style）保留，只更新 content。
        let mut plain = match notes.get("plain") {
            None => Map::new(),
            Some(Value::Object(plain)) => plain.clone(),
            Some(_) => return Err(unknown_shape("notes.plain")),
        };
        plain.insert("content".into(), Value::String(clean.plain.clone()));
        notes.insert("plain".into(), Value::Object(plain));

        let mut real_html = match notes.get("realHTML") {
            None => Map::new(),
            Some(Value::Object(real)) => real.clone(),
            Some(_) => return Err(unknown_shape("notes.realHTML")),
        };
        real_html.insert("content".into(), Value::String(clean.html.clone()));
        notes.insert("realHTML".into(), Value::Object(real_html));

        // ops 只在没有旧版 ops 时生成；已有 ops/html 副字段原样保留。
        if !notes.contains_key("ops") {
            notes.insert("ops".into(), ops_for_plain(&clean.plain));
        }
        let changed = set_field(session, owner, "notes", Some(Value::Object(notes.clone())))?;
        return Ok((notes, clean.plain, changed));
    }

    let content = text_input.unwrap_or_default();
    if content.is_empty() {
        return Err(CommandError::BadArgs(
            "笔记内容不能为空；删除笔记请用 edit.removeNote".into(),
        ));
    }
    if RICH_NOTES.iter().any(|k| notes.contains_key(*k)) {
        if flag(args, "discardFormatting") != Some(true) {
            return Err(CommandError::BadArgs(
                "这条笔记带有格式，本软件还只能写纯文本；确认丢掉格式请加 discardFormatting: true；写入富文本请用 html 参数".into(),
            ));
        }
        for k in RICH_NOTES {
            notes.shift_remove(k);
        }
    }
    let mut plain = match notes.get("plain") {
        None => Map::new(),
        Some(Value::Object(plain)) => plain.clone(),
        Some(_) => return Err(unknown_shape("notes.plain")),
    };
    plain.insert("content".into(), Value::String(content.to_string()));
    notes.insert("plain".into(), Value::Object(plain));
    let plain_text = content.to_string();
    let changed = set_field(session, owner, "notes", Some(Value::Object(notes.clone())))?;
    Ok((notes, plain_text, changed))
}

/// `insert.note`（#218）：插入富文本或纯文本笔记。
///
/// - `html`：富文本 HTML，白名单净化后写入 `realHTML.content`，同步抽取 `plain.content`；
/// - `text`：纯文本（与已有行为一致，已有富文本需 discardFormatting 确认）。
pub(super) fn insert_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (notes, plain, _changed) = write_note_rich(session, key, args)?;
    Ok(json!({
        "topic": super::id_of(session, key),
        "plain": plain,
        "html": notes.get("realHTML").and_then(|r| r.get("content")).cloned().unwrap_or(Value::Null),
    }))
}

/// `note.edit`（#219）：编辑/删除笔记、设置画布显示方式。与 elements.rs 语义一致，
/// 另支持 `html` 富文本编辑（不经 discardFormatting，格式本身就是要写的内容）。
pub(super) fn edit_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let remove = flag(args, "remove") == Some(true);
    let display = text(args, "display");
    let has_html = args.contains_key("html");
    let has_text = args.contains_key("text");
    if remove && (has_text || has_html || display.is_some()) {
        return Err(CommandError::BadArgs(
            "remove 不能和 text、html、display 一起用".into(),
        ));
    }
    if remove {
        set_field(session, owner, "notes", None)?;
        return Ok(Value::Null);
    }
    if !has_text && !has_html && display.is_none() {
        return Err(CommandError::BadArgs(
            "请填 text、html、display 或 remove 之一".into(),
        ));
    }
    if has_text || has_html {
        write_note_rich(session, key, args)?;
    }
    if let Some(display) = display {
        if field(session, owner, "notes").is_none() {
            return Err(CommandError::BadArgs("主题没有笔记".into()));
        }
        let value = match display {
            "icon" | "block" => Some(Value::String(display.into())),
            "sheet" => None,
            other => {
                return Err(CommandError::BadArgs(format!(
                    "display 取 icon、block 或 sheet（跟随画布），不是 {other}"
                )));
            }
        };
        set_field(session, owner, "notesDisplay", value)?;
    }
    Ok(Value::Null)
}

/// `note.displayAll`（#221）：批量显示/隐藏当前画布上所有笔记。
///
/// 真实行为：遍历画布主题树（显式栈），为每条有笔记的主题写入 `notesDisplay: "block"`
/// （关闭时移除主题级覆盖），同时设置画布级 `topicNotesDisplay` 总开关。
/// 批量操作在同一条命令事务里，撤销一步全部还原；无笔记的主题不写覆盖字段。
pub(super) fn notes_display_all(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = super::sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let current =
        field(session, owner, "topicNotesDisplay").and_then(Value::as_str) == Some("block");
    let enabled = flag(args, "enabled").unwrap_or(!current);

    let root = session.doc().sheets()[sheet_idx].root;
    // 先收集有笔记的主题（只读扫描，再统一修改）。
    let mut noted: Vec<mm_model::TopicKey> = Vec::new();
    for key in session.doc().walk(root) {
        let Some(topic) = session.doc().topic(key) else {
            continue;
        };
        if topic.extra.get("notes").is_some() {
            noted.push(key);
        }
    }

    let mut affected = 0usize;
    for key in &noted {
        let target = Owner::Topic(*key);
        let prev = field(session, target, "notesDisplay").and_then(Value::as_str);
        let want = if enabled { Some("block") } else { None };
        if prev != want {
            set_field(
                session,
                target,
                "notesDisplay",
                want.map(|v| Value::String(v.into())),
            )?;
            affected += 1;
        }
    }
    // 画布总开关：开启写 block。关闭时：值为 block 则删字段回到缺省；
    // 文件里显式写着 "icon" 是用户的明确选择（已是关闭状态），原样保留不动。
    let sheet_changed = if enabled {
        set_field(
            session,
            owner,
            "topicNotesDisplay",
            Some(Value::String("block".into())),
        )?
    } else {
        let cur = field(session, owner, "topicNotesDisplay").and_then(Value::as_str);
        if cur == Some("block") {
            set_field(session, owner, "topicNotesDisplay", None)?
        } else {
            false
        }
    };

    Ok(json!({
        "sheetIndex": sheet_idx,
        "enabled": enabled,
        "shown": if enabled { affected } else { 0 },
        "hidden": if enabled { 0 } else { affected },
        "notedTopics": noted.len(),
        "sheetChanged": sheet_changed,
    }))
}
