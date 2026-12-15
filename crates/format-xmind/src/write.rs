use crate::FormatError;
use mm_model::{Document, TopicKey};
use serde_json::Value;

enum Task<'a> {
    Lit(&'static str),
    /// 写出 `"类别":[`。
    OpenGroup(&'a str),
    Sheet(usize),
    SheetTail(usize),
    Topic(TopicKey),
}

/// 把文档写成 `content.json`。
///
/// 已知字段在前，不认识的字段按读入时的顺序跟在后面。用显式栈遍历，深树不会耗尽调用栈。
pub(crate) fn content_json(doc: &Document) -> Result<Vec<u8>, FormatError> {
    let mut out = Vec::with_capacity(doc.live_count() * 96 + 256);
    let mut stack: Vec<Task<'_>> = vec![Task::Lit("]")];
    for i in (0..doc.sheets().len()).rev() {
        stack.push(Task::Sheet(i));
        if i > 0 {
            stack.push(Task::Lit(","));
        }
    }
    out.push(b'[');

    while let Some(task) = stack.pop() {
        match task {
            Task::Lit(text) => out.extend_from_slice(text.as_bytes()),
            Task::OpenGroup(kind) => {
                string(&mut out, kind)?;
                out.extend_from_slice(b":[");
            }
            Task::Sheet(i) => {
                let sheet = &doc.sheets()[i];
                out.extend_from_slice(b"{\"id\":");
                string(&mut out, &sheet.id)?;
                if let Some(title) = &sheet.title {
                    out.extend_from_slice(b",\"title\":");
                    string(&mut out, title)?;
                }
                out.extend_from_slice(b",\"rootTopic\":");
                stack.push(Task::SheetTail(i));
                stack.push(Task::Topic(sheet.root));
            }
            Task::SheetTail(i) => {
                let sheet = &doc.sheets()[i];
                for (key, value) in &sheet.extra {
                    let shadowed = matches!(key.as_str(), "id" | "rootTopic")
                        || (key == "title" && sheet.title.is_some());
                    if !shadowed {
                        out.push(b',');
                        member(&mut out, key, value)?;
                    }
                }
                out.push(b'}');
            }
            Task::Topic(key) => topic(doc, key, &mut out, &mut stack)?,
        }
    }
    Ok(out)
}

fn topic<'a>(
    doc: &'a Document,
    key: TopicKey,
    out: &mut Vec<u8>,
    stack: &mut Vec<Task<'a>>,
) -> Result<(), FormatError> {
    let topic = doc
        .topic(key)
        .ok_or(FormatError::Model(mm_model::ModelError::NoSuchTopic))?;
    let mut sep = Separator(true);
    out.push(b'{');
    if !topic.id.is_empty() {
        sep.write(out);
        out.extend_from_slice(b"\"id\":");
        string(out, &topic.id)?;
    }
    if let Some(title) = &topic.title {
        sep.write(out);
        out.extend_from_slice(b"\"title\":");
        string(out, title)?;
    }
    if let Some(structure) = &topic.structure {
        sep.write(out);
        out.extend_from_slice(b"\"structureClass\":");
        string(out, structure)?;
    }
    if topic.folded {
        sep.write(out);
        out.extend_from_slice(b"\"branch\":\"folded\"");
    }

    let groups: Vec<(&str, &[TopicKey])> = std::iter::once(("attached", topic.children()))
        .chain(
            topic
                .aux()
                .iter()
                .map(|g| (g.kind.as_str(), g.items.as_slice())),
        )
        .filter(|(_, items)| !items.is_empty())
        .collect();

    for (name, value) in &topic.extra {
        // 已经由模型字段写出的键不再重复写。
        let shadowed = match name.as_str() {
            "id" => !topic.id.is_empty(),
            "title" => topic.title.is_some(),
            "structureClass" => topic.structure.is_some(),
            "branch" => topic.folded,
            "children" => !groups.is_empty(),
            _ => false,
        };
        if !shadowed {
            sep.write(out);
            member(out, name, value)?;
        }
    }

    if groups.is_empty() {
        out.push(b'}');
        return Ok(());
    }
    sep.write(out);
    out.extend_from_slice(b"\"children\":{");
    stack.push(Task::Lit("}}"));
    for (gi, (kind, items)) in groups.iter().enumerate().rev() {
        stack.push(Task::Lit("]"));
        for (ci, &child) in items.iter().enumerate().rev() {
            stack.push(Task::Topic(child));
            if ci > 0 {
                stack.push(Task::Lit(","));
            }
        }
        stack.push(Task::OpenGroup(kind));
        if gi > 0 {
            stack.push(Task::Lit(","));
        }
    }
    Ok(())
}

struct Separator(bool);

impl Separator {
    fn write(&mut self, out: &mut Vec<u8>) {
        if self.0 {
            self.0 = false;
        } else {
            out.push(b',');
        }
    }
}

fn string(out: &mut Vec<u8>, text: &str) -> Result<(), FormatError> {
    Ok(serde_json::to_writer(out, text)?)
}

fn member(out: &mut Vec<u8>, name: &str, value: &Value) -> Result<(), FormatError> {
    string(out, name)?;
    out.push(b':');
    Ok(serde_json::to_writer(out, value)?)
}
