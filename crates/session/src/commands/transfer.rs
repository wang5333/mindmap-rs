//! 文本类格式的导入和导出：Markdown、OPML、FreeMind。
//!
//! - 导出只读文档，写到 `path`，不进撤销历史；
//! - 导入把文件建成当前文档末尾的一张新画布：主题先在文档外搭成树，再用一个
//!   [`Op::InsertSheet`] 接入，所以一次撤销就能整张拿掉。原版导入时是新开一个文件，
//!   本软件改成新画布，是为了让导入能撤销（本软件自定）。
//!
//! 各格式的具体写法和读法见 `mm-export`、`mm-import` 里对应模块的说明，都未经原版确认。

use super::{Args, flag, sheet, text, write_export};
use crate::{CommandError, Session};
use mm_export::TextExport;
use mm_format_xmind::{DEFAULT_STRUCTURE, root_topic_extra, sheet_extra};
use mm_import::{ImportError, MAX_INPUT_BYTES, Outline};
use mm_model::{Document, Op, Sheet, Topic, TopicKey};
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

// ---- 导出 ----

const MARKDOWN_EXPORT_NOTE: &str = "写法为本软件自定、未经原版确认：中心主题为一级标题，前 6 层用标题，更深的用列表；只导出普通子主题的标题和纯文本备注";
const OPML_EXPORT_NOTE: &str = "写法为本软件自定、未经原版确认：标题写在 text，纯文本备注写在 _note；只导出普通子主题，不写折叠状态";

pub(super) fn export_markdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(
        session,
        args,
        |doc, root, _| mm_export::markdown(doc, root),
        MARKDOWN_EXPORT_NOTE,
    )
}

pub(super) fn export_opml(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(session, args, mm_export::opml, OPML_EXPORT_NOTE)
}

fn export_with(
    session: &mut Session,
    args: &Args,
    render: fn(&Document, TopicKey, &str) -> TextExport,
    note: &str,
) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let index = sheet(session, args)?;
    let doc = session.doc();
    let target = doc
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let title = target.title.clone().unwrap_or_default();
    let result = render(doc, target.root, &title);
    write_export(path, result.text.as_bytes(), overwrite)?;
    Ok(json!({
        "path": path.display().to_string(),
        "topics": result.topics,
        // 以下两项不为零时，有内容没有导出。
        "skippedTopics": result.skipped_topics,
        "skippedRichNotes": result.skipped_rich_notes,
        "unconfirmed": note,
    }))
}

// ---- 导入 ----

const MARKDOWN_IMPORT_NOTE: &str = "读法为本软件自定、未经原版确认：标题和列表项成为主题，其他文字成为前一个主题的备注；行内格式原样保留为文字";
const OPML_IMPORT_NOTE: &str =
    "读法为本软件自定、未经原版确认：outline 的 text 为标题，_note 为备注";
const FREEMIND_IMPORT_NOTE: &str = "读法为本软件自定、未经原版确认：只转换标题、纯文本备注、折叠和网页链接；样式、图标、连线等见 skipped";

pub(super) fn import_markdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    import_with(session, args, mm_import::markdown, MARKDOWN_IMPORT_NOTE)
}

pub(super) fn import_opml(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    import_with(session, args, mm_import::opml, OPML_IMPORT_NOTE)
}

pub(super) fn import_freemind(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    import_with(session, args, mm_import::freemind, FREEMIND_IMPORT_NOTE)
}

fn import_with(
    session: &mut Session,
    args: &Args,
    parse: fn(&[u8], &str) -> Result<Outline, ImportError>,
    note: &str,
) -> Result<Value, CommandError> {
    let (bytes, fallback) = match (text(args, "path"), text(args, "text")) {
        (Some(path), None) => {
            let path = Path::new(path);
            // 多读一个字节，超过上限时由解析器报错，不会把超大文件整个读进内存。
            let mut bytes = Vec::new();
            std::fs::File::open(path)?
                .take(MAX_INPUT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "导入".into());
            (bytes, stem)
        }
        (None, Some(content)) => (content.as_bytes().to_vec(), "导入".to_string()),
        _ => {
            return Err(CommandError::BadArgs(
                "path（文件）和 text（内容）必须给且只给一个".into(),
            ));
        }
    };
    let outline = parse(&bytes, &fallback)?;
    let sheet_title = text(args, "title")
        .map(str::to_string)
        .or_else(|| outline.title.clone())
        .unwrap_or(fallback);

    let mut has_children = vec![false; outline.nodes.len()];
    for node in &outline.nodes {
        if let Some(flag) = node.parent.and_then(|p| has_children.get_mut(p)) {
            *flag = true;
        }
    }
    let mut keys: Vec<TopicKey> = Vec::with_capacity(outline.nodes.len());
    for (i, node) in outline.nodes.iter().enumerate() {
        let mut topic = Topic::new(String::new(), Some(node.title.clone()));
        if i == 0 {
            topic.structure = Some(DEFAULT_STRUCTURE.into());
            topic.extra = root_topic_extra();
        }
        topic.folded = node.folded && has_children.get(i).copied().unwrap_or(false);
        if let Some(content) = &node.note {
            // 与 insert.note 写法相同：只写纯文本（docs/format/02 §10）。
            topic
                .extra
                .insert("notes".into(), json!({ "plain": { "content": content } }));
        }
        if let Some(link) = &node.link {
            topic
                .extra
                .insert("href".into(), Value::String(link.clone()));
        }
        let key = session.new_detached(topic)?;
        if let Some(parent) = node.parent {
            let parent = keys
                .get(parent)
                .copied()
                .ok_or_else(|| CommandError::Internal("导入结果的父主题排在子主题之后".into()))?;
            session.link_detached(parent, key)?;
        }
        keys.push(key);
    }
    let root = keys
        .first()
        .copied()
        .ok_or_else(|| CommandError::Internal("导入结果为空".into()))?;
    let id = session.fresh_id();
    let index = session.doc().sheets().len();
    session.apply(Op::InsertSheet {
        index,
        sheet: Box::new(Sheet {
            id: id.clone(),
            title: Some(sheet_title),
            root,
            extra: sheet_extra(),
        }),
    })?;
    let root_id = session
        .doc()
        .topic(root)
        .map(|t| t.id.clone())
        .unwrap_or_default();

    // P1 #39：源文件里的跨主题引用（FreeMind arrowlink 等）建为真实关系线，
    // 端点 pin 住防止删除悬空；与 import_ext 的插入管线同一语义。
    let mut relationships_created = 0usize;
    let mut relationships_dropped = 0usize;
    if !outline.relationships.is_empty() {
        let mut entries: Vec<Value> = Vec::new();
        let mut pinned: Vec<TopicKey> = Vec::new();
        for (end1_idx, end2_idx) in &outline.relationships {
            let (Some(&k1), Some(&k2)) = (keys.get(*end1_idx), keys.get(*end2_idx)) else {
                relationships_dropped += 1;
                continue;
            };
            if k1 == k2 {
                relationships_dropped += 1;
                continue;
            }
            let ids_pair = match (session.doc().topic(k1), session.doc().topic(k2)) {
                (Some(t1), Some(t2)) => (t1.id.clone(), t2.id.clone()),
                _ => {
                    relationships_dropped += 1;
                    continue;
                }
            };
            let rel_id = session.fresh_id();
            entries.push(json!({
                "id": rel_id,
                "end1Id": ids_pair.0,
                "end2Id": ids_pair.1,
            }));
            pinned.push(k1);
            pinned.push(k2);
            relationships_created += 1;
        }
        if !entries.is_empty() {
            session.apply(Op::SetRelationshipList {
                sheet: index,
                value: Some(Value::Array(entries)),
            })?;
            for key in pinned {
                if !session.doc().topic(key).is_some_and(|t| t.pinned) {
                    session.apply(Op::SetPinned {
                        topic: key,
                        pinned: true,
                    })?;
                }
            }
        }
    }

    Ok(json!({
        "sheet": id,
        "sheetIndex": index,
        "rootTopic": root_id,
        "topics": keys.len(),
        "relationships": relationships_created,
        "relationshipsDropped": relationships_dropped,
        // 文件里没有转换的内容：元素名或 @属性名 → 出现次数。
        "skipped": outline.skipped,
        "unconfirmed": note,
    }))
}

// ---- TextBundle ----

const TEXTBUNDLE_NOTE: &str = "写法为本软件自定、未经原版确认：text.md 就是 Markdown 导出的文本，info.json 是 TextBundle 第 2 版的最小字段";

pub(super) fn export_textbundle(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext != "textbundle" && ext != "textpack" {
        return Err(CommandError::BadArgs(
            "TextBundle 导出路径要以 .textbundle 或 .textpack 结尾".into(),
        ));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let index = sheet(session, args)?;
    let doc = session.doc();
    let target = doc
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let result = mm_export::markdown(doc, target.root);
    // 收集画布主题上引用的包内图片与附件资源，导出到 assets/ 并在 Markdown 中附加相对引用
    let mut assets: Vec<(String, Vec<u8>)> = Vec::new();
    let mut seen_assets = std::collections::HashSet::new();
    let mut asset_refs: Vec<String> = Vec::new();
    for key in doc.walk(target.root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let label = topic.title_str().trim();
        let display_label = if label.is_empty() { "资源" } else { label };
        if let Some(src) = topic
            .extra
            .get("image")
            .and_then(|v| v.get("src"))
            .and_then(Value::as_str)
            .and_then(|s| s.strip_prefix("xap:"))
            && let Ok(Some(bytes)) = session.package().entry_bytes(src)
        {
            let file_name = Path::new(src)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("image.png")
                .to_string();
            if seen_assets.insert(file_name.clone()) {
                assets.push((file_name.clone(), bytes));
            }
            asset_refs.push(format!("![{display_label}](assets/{file_name})"));
        }
        if let Some(href) = topic
            .extra
            .get("href")
            .and_then(Value::as_str)
            .and_then(|s| s.strip_prefix("xap:"))
            && let Ok(Some(bytes)) = session.package().entry_bytes(href)
        {
            let file_name = Path::new(href)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("attachment.bin")
                .to_string();
            if seen_assets.insert(file_name.clone()) {
                assets.push((file_name.clone(), bytes));
            }
            asset_refs.push(format!("[{display_label}](assets/{file_name})"));
        }
    }
    let mut md_text = result.text.clone();
    if !asset_refs.is_empty() {
        if !md_text.ends_with('\n') {
            md_text.push('\n');
        }
        for r in &asset_refs {
            md_text.push_str("- ");
            md_text.push_str(r);
            md_text.push('\n');
        }
    }

    if ext == "textpack" {
        let bytes =
            mm_export::textpack_with_assets(&md_text, &assets).map_err(CommandError::BadArgs)?;
        write_export(path, &bytes, overwrite)?;
    } else {
        if overwrite {
            if path.exists() {
                std::fs::remove_dir_all(path)?;
            }
            std::fs::create_dir_all(path)?;
        } else {
            match std::fs::create_dir(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(CommandError::BadArgs(format!(
                        "{} 已存在；确认覆盖请加 overwrite: true",
                        path.display()
                    )));
                }
                Err(e) => return Err(e.into()),
            }
        }
        std::fs::write(path.join("info.json"), mm_export::TEXTBUNDLE_INFO)?;
        std::fs::write(path.join("text.md"), md_text.as_bytes())?;
        if !assets.is_empty() {
            let assets_dir = path.join("assets");
            std::fs::create_dir_all(&assets_dir)?;
            for (name, bytes) in &assets {
                std::fs::write(assets_dir.join(name), bytes)?;
            }
        }
    }
    Ok(json!({
        "path": path.display().to_string(),
        "topics": result.topics,
        "assetsCount": assets.len(),
        "skippedTopics": result.skipped_topics,
        "skippedRichNotes": result.skipped_rich_notes,
        "unconfirmed": TEXTBUNDLE_NOTE,
    }))
}
