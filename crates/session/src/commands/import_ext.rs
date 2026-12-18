//! 安全提醒、扩展导入与自定义风格导入导出命令（Module 2）：
//! - 安全提醒：`file.securityPrompt`
//! - 扩展导入：`import.otherMindMap`、`import.textBundle`、`import.word`、`import.customTheme`、`import.template`
//! - 拖放与粘贴：`import.dragFile`、`import.dragFolder`、`import.pasteContent`
//! - 风格导出：`export.customTheme`

use super::fields::{Owner, set_field};
use super::{Args, flag, id_of, required_topic, sheet, text, topic, write_export};
use crate::{CommandError, Session};
use mm_format_xmind::{DEFAULT_STRUCTURE, root_topic_extra, sheet_extra};
use mm_import::{MAX_INPUT_BYTES, Outline};
use mm_model::{Op, Sheet, Topic, TopicKey};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::path::Path;

fn read_bounded(path: &Path) -> Result<Vec<u8>, CommandError> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(CommandError::BadArgs(format!(
            "文件超过导入大小上限（{} 字节）",
            MAX_INPUT_BYTES
        )));
    }
    Ok(bytes)
}

fn insert_outline_sheet(
    session: &mut Session,
    outline: &Outline,
    sheet_title: String,
) -> Result<Value, CommandError> {
    let mut has_children = vec![false; outline.nodes.len()];
    for node in &outline.nodes {
        if let Some(f) = node.parent.and_then(|p| has_children.get_mut(p)) {
            *f = true;
        }
    }
    let mut keys: Vec<TopicKey> = Vec::with_capacity(outline.nodes.len());
    for (i, node) in outline.nodes.iter().enumerate() {
        let mut t = Topic::new(String::new(), Some(node.title.clone()));
        if i == 0 {
            t.structure = Some(DEFAULT_STRUCTURE.into());
            t.extra = root_topic_extra();
        }
        t.folded = node.folded && has_children.get(i).copied().unwrap_or(false);
        if let Some(content) = &node.note {
            t.extra
                .insert("notes".into(), json!({ "plain": { "content": content } }));
        }
        if let Some(link) = &node.link {
            t.extra.insert("href".into(), Value::String(link.clone()));
        }
        let key = session.new_detached(t)?;
        if let Some(parent) = node.parent {
            let parent_key = keys
                .get(parent)
                .copied()
                .ok_or_else(|| CommandError::Internal("导入父主题顺序异常".into()))?;
            session.link_detached(parent_key, key)?;
        }
        keys.push(key);
    }
    let root = keys
        .first()
        .copied()
        .ok_or_else(|| CommandError::Internal("导入结果为空".into()))?;
    let id = session.fresh_id();
    let idx = session.doc().sheets().len();
    session.apply(Op::InsertSheet {
        index: idx,
        sheet: Box::new(Sheet {
            id: id.clone(),
            title: Some(sheet_title),
            root,
            extra: sheet_extra(),
        }),
    })?;
    Ok(json!({
        "sheet": id,
        "sheetIndex": idx,
        "rootTopic": id_of(session, root),
        "topics": keys.len(),
        "skipped": outline.skipped,
    }))
}

fn normalize_file_uri(raw: &str, trailing_slash: bool) -> Result<String, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CommandError::BadArgs("路径不能为空".into()));
    }
    let mut uri = if trimmed.starts_with("file://") {
        trimmed.to_string()
    } else {
        let abs = std::path::absolute(Path::new(trimmed))?;
        let s = abs
            .to_str()
            .ok_or_else(|| CommandError::BadArgs("路径包含非 UTF-8 字符".into()))?;
        let encoded = s.replace(' ', "%20");
        if encoded.starts_with('/') {
            format!("file://{encoded}")
        } else {
            format!("file:///{encoded}")
        }
    };
    if trailing_slash && !uri.ends_with('/') {
        uri.push('/');
    }
    Ok(uri)
}

pub(super) struct SecurityVerdict {
    pub target: String,
    pub kind: &'static str,
    pub risk: &'static str,
    pub trusted: bool,
    pub requires_prompt: bool,
    pub warning: Option<&'static str>,
}

impl SecurityVerdict {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "target": self.target,
            "kind": self.kind,
            "risk": self.risk,
            "trusted": self.trusted,
            "requiresPrompt": self.requires_prompt,
            "warning": if self.requires_prompt { self.warning } else { None },
        })
    }
}

pub(super) fn trust_security_target(
    session: &mut Session,
    raw_target: &str,
) -> Result<(), CommandError> {
    let mut trusted_list: Vec<String> = session
        .preference("trustedTargets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if !trusted_list.iter().any(|x| x == raw_target) {
        trusted_list.push(raw_target.to_string());
        session.set_preference(
            "trustedTargets",
            Value::Array(trusted_list.into_iter().map(Value::String).collect()),
        )?;
    }
    Ok(())
}

pub(super) fn evaluate_security_target(session: &Session, raw_target: &str) -> SecurityVerdict {
    let trusted_list: Vec<String> = session
        .preference("trustedTargets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let lower = raw_target.to_ascii_lowercase();
    let (kind, risk, warning) = if lower.starts_with("xmind:#") {
        ("topicLink", "none", None)
    } else if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
    {
        (
            "dangerousScheme",
            "high",
            Some("目标包含高风险脚本或数据协议，已禁止自动打开"),
        )
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        (
            "externalWeb",
            "medium",
            Some("即将打开外部网页链接，请确认来源可信"),
        )
    } else if lower.ends_with(".sh")
        || lower.ends_with(".exe")
        || lower.ends_with(".app")
        || lower.ends_with(".command")
        || lower.ends_with(".bat")
        || lower.ends_with(".cmd")
        || lower.ends_with(".ps1")
        || lower.ends_with(".vbs")
        || lower.ends_with(".msi")
        || lower.ends_with(".dmg")
        || lower.ends_with(".pkg")
    {
        (
            "executable",
            "high",
            Some("目标是可执行文件或脚本，存在较高安全风险"),
        )
    } else {
        (
            "localFile",
            "medium",
            Some("即将打开本地文件或目录，请确认路径安全"),
        )
    };

    let trusted = trusted_list.iter().any(|x| x == raw_target);
    let requires_prompt = risk != "none" && !trusted;
    SecurityVerdict {
        target: raw_target.to_string(),
        kind,
        risk,
        trusted,
        requires_prompt,
        warning,
    }
}

/// 1. `file.securityPrompt`：打开本地文件/外部链接前的安全评估与可信白名单管理。
pub(super) fn security_prompt(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "clearTrusted") == Some(true) {
        session.set_preference("trustedTargets", json!([]))?;
        return Ok(json!({ "cleared": true, "trustedCount": 0 }));
    }

    let raw_target = if let Some(t) = text(args, "target") {
        t.trim().to_string()
    } else if let Some(key) = topic(session, args, "topic")? {
        session
            .doc()
            .topic(key)
            .and_then(|t| t.extra.get("href"))
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("该主题没有链接可供检查".into()))?
            .to_string()
    } else {
        return Err(CommandError::BadArgs(
            "请提供 target 或带链接的 topic".into(),
        ));
    };

    if raw_target.is_empty() {
        return Err(CommandError::BadArgs("target 不能为空".into()));
    }

    if flag(args, "trust") == Some(true) {
        trust_security_target(session, &raw_target)?;
    }

    Ok(evaluate_security_target(session, &raw_target).to_json())
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn extract_xml_tag_texts(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find(&open) {
        let after_open = &rest[pos + open.len()..];
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let body = &after_open[gt + 1..];
        let Some(end) = body.find(&close) else {
            break;
        };
        let text = xml_unescape(body[..end].trim());
        if !text.is_empty() {
            out.push(text);
        }
        rest = &body[end + close.len()..];
    }
    out
}

fn extract_xml_attr(xml: &str, attr: &str) -> Vec<String> {
    let needle = format!("{attr}=\"");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let Some(end) = after.find('"') else {
            break;
        };
        let val = xml_unescape(after[..end].trim());
        if !val.is_empty() {
            out.push(val);
        }
        rest = &after[end + 1..];
    }
    out
}

fn markdown_from_lines(root_title: &str, lines: &[String]) -> String {
    let mut md = format!("# {root_title}\n");
    for line in lines {
        md.push_str("- ");
        md.push_str(line);
        md.push('\n');
    }
    md
}

/// 2. `import.otherMindMap`：导入其他思维导图格式（FreeMind/OPML/MindManager/MindNode/MindMaster/iThoughts/MindMeister/Lighten）。
pub(super) fn import_other_mindmap(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let (bytes, stem, ext) = match (text(args, "path"), text(args, "text")) {
        (Some(path_str), None) => {
            let p = Path::new(path_str);
            let b = read_bounded(p)?;
            let s = p
                .file_stem()
                .and_then(|x| x.to_str())
                .filter(|x| !x.trim().is_empty())
                .unwrap_or("导入导图")
                .to_string();
            let e = p
                .extension()
                .and_then(|x| x.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            (b, s, e)
        }
        (None, Some(t)) => (t.as_bytes().to_vec(), "导入导图".into(), String::new()),
        _ => {
            return Err(CommandError::BadArgs(
                "path（文件）和 text（内容）必须给且只给一个".into(),
            ));
        }
    };

    let format = text(args, "format")
        .map(str::to_ascii_lowercase)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| match ext.as_str() {
            "mm" => "freemind".into(),
            "opml" => "opml".into(),
            "mmap" => "mindmanager".into(),
            "mindnode" => "mindnode".into(),
            "emmx" => "mindmaster".into(),
            "itmz" => "ithoughts".into(),
            "mind" => "mindmeister".into(),
            "lighten" => "lighten".into(),
            _ => "auto".into(),
        });

    let outline = match format.as_str() {
        "freemind" | "mm" => mm_import::freemind(&bytes, &stem)?,
        "opml" => mm_import::opml(&bytes, &stem)?,
        "mindmanager" | "mmap" | "mindmaster" | "emmx" | "ithoughts" | "itmz" | "mindmeister"
        | "mind" | "mindnode" | "lighten" | "auto" => {
            // 优先识别 FreeMind / OPML XML
            let as_text = if bytes.starts_with(b"PK\x03\x04") {
                let opened = mm_format_xmind::open(bytes.clone())?;
                let mut found = None;
                for candidate in [
                    "Document.xml",
                    "document.xml",
                    "map.xml",
                    "content.xml",
                    "map.json",
                ] {
                    if let Ok(Some(entry)) = opened.package.entry_bytes(candidate)
                        && let Ok(s) = String::from_utf8(entry)
                    {
                        found = Some(s);
                        break;
                    }
                }
                found.ok_or_else(|| {
                    CommandError::BadArgs("压缩导图包中未找到可解析的 XML/JSON 内容".into())
                })?
            } else {
                String::from_utf8(bytes.clone())
                    .map_err(|_| CommandError::BadArgs("导入内容不是有效的 UTF-8 文本".into()))?
            };

            let trimmed = as_text.trim_start();
            if trimmed.contains("<map") && trimmed.contains("<node") {
                mm_import::freemind(as_text.as_bytes(), &stem)?
            } else if trimmed.contains("<opml") {
                mm_import::opml(as_text.as_bytes(), &stem)?
            } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
                let val: Value = serde_json::from_str(trimmed)
                    .map_err(|e| CommandError::BadArgs(format!("JSON 解析失败：{e}")))?;
                let md = json_tree_to_markdown(&val, &stem);
                mm_import::markdown(md.as_bytes(), &stem)?
            } else if let Some(md) = nested_xml_to_markdown(&as_text, &stem) {
                mm_import::markdown(md.as_bytes(), &stem)?
            } else {
                let mut extracted = extract_xml_attr(&as_text, "PlainText");
                if extracted.is_empty() {
                    extracted = extract_xml_attr(&as_text, "TEXT");
                }
                if extracted.is_empty() {
                    extracted = extract_xml_attr(&as_text, "text");
                }
                if extracted.is_empty() {
                    extracted = extract_xml_tag_texts(&as_text, "title");
                }
                if extracted.is_empty() {
                    mm_import::markdown(as_text.as_bytes(), &stem)?
                } else {
                    let root_t = extracted.first().cloned().unwrap_or_else(|| stem.clone());
                    let md = markdown_from_lines(&root_t, extracted.get(1..).unwrap_or(&[]));
                    mm_import::markdown(md.as_bytes(), &stem)?
                }
            }
        }
        other => {
            return Err(CommandError::BadArgs(format!("不支持的导图格式 {other}")));
        }
    };

    let sheet_title = text(args, "title")
        .map(str::to_string)
        .or_else(|| outline.title.clone())
        .unwrap_or(stem);
    let mut res = insert_outline_sheet(session, &outline, sheet_title)?;
    if let Some(obj) = res.as_object_mut() {
        obj.insert("format".into(), json!(format));
    }
    Ok(res)
}

/// 显式栈保留 JSON 导图（MindMeister `.mind` / Lighten / 通用树形 JSON）的真实多层父子层级。
fn json_tree_to_markdown(val: &Value, fallback_root: &str) -> String {
    fn extract_title(obj: &Map<String, Value>) -> Option<String> {
        for key in ["title", "text", "name", "label"] {
            if let Some(s) = obj.get(key).and_then(Value::as_str) {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.replace(['\r', '\n'], " "));
                }
            }
        }
        None
    }
    fn extract_children(obj: &Map<String, Value>) -> Vec<&Value> {
        let mut out = Vec::new();
        for key in [
            "children",
            "topics",
            "subtopics",
            "nodes",
            "attached",
            "items",
        ] {
            match obj.get(key) {
                Some(Value::Array(arr)) => out.extend(arr.iter()),
                Some(Value::Object(sub)) => {
                    for sub_key in ["attached", "topics", "items", "nodes"] {
                        if let Some(Value::Array(arr)) = sub.get(sub_key) {
                            out.extend(arr.iter());
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    let root_val = if let Some(obj) = val.as_object() {
        obj.get("root")
            .or_else(|| obj.get("rootTopic"))
            .or_else(|| obj.get("map"))
            .unwrap_or(val)
    } else if let Some(arr) = val.as_array() {
        arr.first().unwrap_or(val)
    } else {
        val
    };

    let mut md = String::new();
    let mut emitted = 0usize;
    let mut stack: Vec<(&Value, usize)> = vec![(root_val, 0)];
    while let Some((cur, depth)) = stack.pop() {
        if emitted >= 500 {
            break;
        }
        match cur {
            Value::Object(map) => {
                let mut next_depth = depth;
                if let Some(title) = extract_title(map) {
                    if emitted == 0 {
                        md.push_str("# ");
                        md.push_str(&title);
                        md.push('\n');
                        next_depth = 1;
                    } else {
                        let indent = depth.saturating_sub(1).min(12);
                        for _ in 0..indent {
                            md.push_str("  ");
                        }
                        md.push_str("- ");
                        md.push_str(&title);
                        md.push('\n');
                        next_depth = depth + 1;
                    }
                    emitted += 1;
                }
                let children = extract_children(map);
                if !children.is_empty() {
                    for child in children.into_iter().rev() {
                        stack.push((child, next_depth));
                    }
                } else if emitted == 0 {
                    for v in map.values().rev() {
                        if v.is_object() || v.is_array() {
                            stack.push((v, depth));
                        }
                    }
                }
            }
            Value::Array(arr) => {
                for item in arr.iter().rev() {
                    stack.push((item, depth));
                }
            }
            _ => {}
        }
    }
    if emitted == 0 {
        format!("# {fallback_root}\n")
    } else {
        md
    }
}

fn read_xml_attr(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let pos = tag.find(&needle)?;
    let rest = &tag[pos + needle.len()..];
    let end = rest.find('"')?;
    let val = rest[..end]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    let trimmed = val.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.replace(['\r', '\n'], " "))
    }
}

/// 显式栈解析嵌套 XML 导图（MindManager `.mmap` `<Topic>`、iThoughts `.itmz` `<topic>`、MindMaster `<Shape>`）保留真实层级。
fn nested_xml_to_markdown(xml: &str, fallback_root: &str) -> Option<String> {
    let mut nodes: Vec<(usize, String)> = Vec::new();
    let mut depth = 0usize;
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && nodes.len() < 500 {
        let Some(rel_lt) = xml[i..].find('<') else {
            break;
        };
        let lt = i + rel_lt;
        let Some(rel_gt) = xml[lt + 1..].find('>') else {
            break;
        };
        let gt = lt + 1 + rel_gt;
        let tag_body = xml[lt + 1..gt].trim();
        i = gt + 1;

        if tag_body.is_empty() || tag_body.starts_with('?') || tag_body.starts_with('!') {
            continue;
        }
        let closing = tag_body.starts_with('/');
        let self_closing = tag_body.ends_with('/');
        let name_part = tag_body
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        let local_name = name_part.rsplit(':').next().unwrap_or(name_part);
        let is_topic_tag = matches!(
            local_name,
            "Topic" | "topic" | "SubTopic" | "node" | "outline" | "Shape"
        );
        if !is_topic_tag {
            // MindManager 将文字放在 <Topic> 内部的 <Text PlainText="..."/> 中
            if !closing
                && local_name == "Text"
                && depth > 0
                && let Some(title) = read_xml_attr(tag_body, "PlainText")
            {
                nodes.push((depth.saturating_sub(1), title));
            }
            continue;
        }
        if closing {
            depth = depth.saturating_sub(1);
            continue;
        }
        let inline_title = read_xml_attr(tag_body, "PlainText")
            .or_else(|| read_xml_attr(tag_body, "TEXT"))
            .or_else(|| read_xml_attr(tag_body, "text"))
            .or_else(|| read_xml_attr(tag_body, "title"));
        if let Some(title) = inline_title {
            nodes.push((depth, title));
        }
        if !self_closing {
            depth += 1;
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let min_depth = nodes.iter().map(|(d, _)| *d).min().unwrap_or(0);
    let mut md = String::new();
    for (idx, (d, title)) in nodes.into_iter().enumerate() {
        let rel = d.saturating_sub(min_depth);
        if idx == 0 {
            md.push_str("# ");
            md.push_str(&title);
            md.push('\n');
        } else {
            let indent = rel.saturating_sub(1).min(12);
            for _ in 0..indent {
                md.push_str("  ");
            }
            md.push_str("- ");
            md.push_str(&title);
            md.push('\n');
        }
    }
    if md.is_empty() {
        Some(format!("# {fallback_root}\n"))
    } else {
        Some(md)
    }
}

/// 3. `import.textBundle`：导入 TextBundle（.textbundle 目录或 .textpack 压缩包），同步打包 `assets/` 资源并绑定主题引用。
pub(super) fn import_text_bundle(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("TextBundle")
        .to_string();

    let mut bundle_assets: std::collections::BTreeMap<String, Vec<u8>> =
        std::collections::BTreeMap::new();
    let md_bytes = if path.is_dir() {
        let assets_dir = path.join("assets");
        if assets_dir.is_dir()
            && let Ok(entries) = std::fs::read_dir(&assets_dir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && let Some(name) = p.file_name().and_then(|n| n.to_str())
                    && let Ok(bytes) = read_bounded(&p)
                {
                    bundle_assets.insert(name.to_string(), bytes);
                }
            }
        }
        let md_path = path.join("text.md");
        if md_path.is_file() {
            read_bounded(&md_path)?
        } else {
            let txt_path = path.join("text.txt");
            if txt_path.is_file() {
                read_bounded(&txt_path)?
            } else {
                return Err(CommandError::BadArgs(
                    "TextBundle 目录中未找到 text.md 或 text.txt".into(),
                ));
            }
        }
    } else {
        let raw = read_bounded(path)?;
        let opened = mm_format_xmind::open(raw)?;
        for info in opened.package.entries() {
            if let Some(rel) = info.name.strip_prefix("assets/")
                && !rel.is_empty()
                && !rel.ends_with('/')
                && let Ok(Some(bytes)) = opened.package.entry_bytes(&info.name)
            {
                let file_name = Path::new(rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel)
                    .to_string();
                bundle_assets.insert(file_name, bytes);
            }
        }
        opened
            .package
            .entry_bytes("text.md")?
            .or(opened.package.entry_bytes("text.txt")?)
            .ok_or_else(|| {
                CommandError::BadArgs("TextPack 压缩包中未找到 text.md 或 text.txt".into())
            })?
    };

    let outline = mm_import::markdown(&md_bytes, &stem)?;
    let sheet_title = text(args, "title")
        .map(str::to_string)
        .or_else(|| outline.title.clone())
        .unwrap_or(stem);
    let mut res = insert_outline_sheet(session, &outline, sheet_title)?;

    // 将 assets/ 资源真实嵌入 .xmind 包，并将引用了 assets/<name> 的主题绑定为包内图片或附件
    let mut imported_assets = 0usize;
    if !bundle_assets.is_empty() {
        let sheet_idx = res
            .get("sheetIndex")
            .and_then(Value::as_u64)
            .map(|v| v as usize)
            .unwrap_or(0);
        let mut staged_uris: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for (name, bytes) in bundle_assets {
            let (_entry, xap_uri) = session.stage_resource(bytes, Some(&name));
            staged_uris.insert(name, xap_uri);
            imported_assets += 1;
        }
        if let Some(sheet_obj) = session.doc().sheets().get(sheet_idx) {
            let topic_keys: Vec<TopicKey> = session.doc().walk(sheet_obj.root).collect();
            for key in topic_keys {
                let Some(t) = session.doc().topic(key) else {
                    continue;
                };
                let title_text = t.title.clone().unwrap_or_default();
                let href_val = t
                    .extra
                    .get("href")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let target_asset = href_val
                    .as_deref()
                    .and_then(|h| h.strip_prefix("assets/"))
                    .map(str::to_string)
                    .or_else(|| {
                        let start = title_text.find("(assets/")?;
                        let after = &title_text[start + "(assets/".len()..];
                        let end = after.find(')')?;
                        Some(after[..end].to_string())
                    });
                if let Some(asset_name) = target_asset
                    && let Some(xap_uri) = staged_uris.get(&asset_name)
                {
                    let lower = asset_name.to_ascii_lowercase();
                    let is_img = lower.ends_with(".png")
                        || lower.ends_with(".jpg")
                        || lower.ends_with(".jpeg")
                        || lower.ends_with(".gif")
                        || lower.ends_with(".webp")
                        || lower.ends_with(".svg");
                    if is_img {
                        let _ = set_field(
                            session,
                            Owner::Topic(key),
                            "image",
                            Some(json!({ "src": xap_uri })),
                        )?;
                    } else {
                        let _ =
                            set_field(session, Owner::Topic(key), "href", Some(json!(xap_uri)))?;
                    }
                }
            }
        }
    }
    if let Some(obj) = res.as_object_mut() {
        obj.insert("importedAssets".into(), json!(imported_assets));
    }
    Ok(res)
}

fn parse_docx_paragraphs(xml: &str) -> Vec<(usize, String)> {
    let mut paragraphs = Vec::new();
    let mut rest = xml;
    while let Some(p_start) = rest.find("<w:p") {
        let after = &rest[p_start + 4..];
        let Some(p_end) = after.find("</w:p>") else {
            break;
        };
        let block = &after[..p_end];
        let mut level: Option<usize> = None;
        if let Some(style_pos) = block.find("w:pStyle") {
            let style_slice = &block[style_pos..];
            if let Some(val_pos) = style_slice.find("w:val=\"") {
                let v_after = &style_slice[val_pos + 7..];
                if let Some(q) = v_after.find('"') {
                    let style_name = v_after[..q].trim();
                    if style_name.eq_ignore_ascii_case("title") {
                        level = Some(0);
                    } else if let Some(num) = style_name
                        .strip_prefix("Heading")
                        .or_else(|| style_name.strip_prefix("heading"))
                        .map(str::trim)
                        .and_then(|n| n.parse::<usize>().ok())
                    {
                        // Heading1 -> depth 0，Heading2 -> depth 1，...
                        level = Some(num.saturating_sub(1).min(8));
                    }
                }
            }
        }
        if level.is_none()
            && let Some(ilvl_pos) = block.find("w:ilvl")
        {
            let slice = &block[ilvl_pos..];
            if let Some(val_pos) = slice.find("w:val=\"") {
                let v_after = &slice[val_pos + 7..];
                if let Some(q) = v_after.find('"')
                    && let Ok(n) = v_after[..q].trim().parse::<usize>()
                {
                    level = Some((n + 1).min(8));
                }
            }
        }
        if level.is_none()
            && let Some(ind_pos) = block.find("w:ind")
        {
            let slice = &block[ind_pos..];
            if let Some(left_pos) = slice.find("w:left=\"") {
                let v_after = &slice[left_pos + 8..];
                if let Some(q) = v_after.find('"')
                    && let Ok(twips) = v_after[..q].trim().parse::<u32>()
                {
                    level = Some(((twips + 180) / 360).min(12) as usize);
                }
            }
        }
        let texts = extract_xml_tag_texts(block, "w:t");
        let joined = texts.join("");
        let trimmed = joined.trim();
        if !trimmed.is_empty() {
            paragraphs.push((level.unwrap_or(1), trimmed.to_string()));
        }
        rest = &after[p_end + 6..];
    }
    paragraphs
}

/// 4. `import.word`：导入 Word（.docx）文档为新画布，精确还原标题样式、列表层级与缩进深度。
pub(super) fn import_word(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
    {
        return Err(CommandError::BadArgs("仅支持导入 .docx 文件".into()));
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Word 文档")
        .to_string();

    let raw = read_bounded(path)?;
    let opened = mm_format_xmind::open(raw)?;
    let doc_xml_bytes = opened
        .package
        .entry_bytes("word/document.xml")?
        .ok_or_else(|| CommandError::BadArgs("DOCX 中缺少 word/document.xml".into()))?;
    let xml = String::from_utf8(doc_xml_bytes)
        .map_err(|_| CommandError::BadArgs("word/document.xml 不是有效 UTF-8".into()))?;
    let paragraphs = parse_docx_paragraphs(&xml);
    if paragraphs.is_empty() {
        return Err(CommandError::BadArgs(
            "Word 文档中没有可导入的段落文本".into(),
        ));
    }

    let mut md = String::new();
    let first_is_root = paragraphs.first().is_some_and(|(d, _)| *d == 0);
    if !first_is_root {
        md.push_str("# ");
        md.push_str(&stem);
        md.push('\n');
    }
    for (idx, (depth, text_line)) in paragraphs.iter().enumerate() {
        if idx == 0 && first_is_root {
            md.push_str("# ");
            md.push_str(text_line);
            md.push('\n');
        } else {
            let indent = depth.saturating_sub(1).min(12);
            for _ in 0..indent {
                md.push_str("  ");
            }
            md.push_str("- ");
            md.push_str(text_line);
            md.push('\n');
        }
    }

    let outline = mm_import::markdown(md.as_bytes(), &stem)?;
    let sheet_title = text(args, "title")
        .map(str::to_string)
        .or_else(|| outline.title.clone())
        .unwrap_or(stem);
    insert_outline_sheet(session, &outline, sheet_title)
}

/// 5. `import.customTheme`：导入 `.xtheme` 自定义风格，并可选应用到指定画布（可撤销）。
pub(super) fn import_custom_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let raw_text = match (text(args, "path"), text(args, "text")) {
        (Some(p), None) => {
            let bytes = read_bounded(Path::new(p))?;
            String::from_utf8(bytes)
                .map_err(|_| CommandError::BadArgs(".xtheme 文件不是有效的 UTF-8 JSON".into()))?
        }
        (None, Some(t)) => t.to_string(),
        _ => {
            return Err(CommandError::BadArgs(
                "path 和 text 必须给且只给一个".into(),
            ));
        }
    };

    let parsed: Value = serde_json::from_str(&raw_text)
        .map_err(|e| CommandError::BadArgs(format!("自定义风格 JSON 解析失败：{e}")))?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| CommandError::BadArgs("自定义风格必须是 JSON 对象".into()))?;
    let theme_val = obj.get("theme").cloned().unwrap_or_else(|| parsed.clone());
    if !theme_val.is_object() {
        return Err(CommandError::BadArgs("风格主题字段必须是对象".into()));
    }
    let name = text(args, "name")
        .or_else(|| obj.get("title").and_then(Value::as_str))
        .or_else(|| obj.get("name").and_then(Value::as_str))
        .unwrap_or("导入风格")
        .to_string();
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| session.fresh_id());

    let apply = flag(args, "apply").unwrap_or(true);
    let mut applied_sheet = None;
    let mut changed = false;
    if apply {
        let idx = sheet(session, args)?;
        changed = set_field(session, Owner::Sheet(idx), "theme", Some(theme_val.clone()))?;
        applied_sheet = Some(idx);
    }

    let entry = json!({
        "id": id,
        "name": name,
        "theme": theme_val,
    });
    session
        .custom_themes
        .retain(|t| t.get("id").and_then(Value::as_str) != Some(id.as_str()));
    session.custom_themes.push(entry);

    Ok(json!({
        "id": id,
        "name": name,
        "applied": apply,
        "sheetIndex": applied_sheet,
        "changed": changed,
        "customThemesCount": session.custom_themes.len(),
    }))
}

/// 6. `import.template`：打开/导入 Xmind 模板文件（.xmt/.xmind），完整保留样式、资源、跨主题链接与关系线（可撤销）。
pub(super) fn import_template(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    let raw = read_bounded(path)?;
    let opened = Session::from_bytes(raw)?;
    if !opened.is_readable() || opened.doc().sheets().is_empty() {
        return Err(CommandError::BadArgs("模板文件不可读或不包含画布".into()));
    }

    // 迁移源模板包中的全部 resources/ 真实字节到当前会话包
    let mut resource_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for info in opened.package().entries() {
        if info.name.starts_with("resources/")
            && !info.name.ends_with('/')
            && let Ok(Some(bytes)) = opened.package().entry_bytes(&info.name)
        {
            let hint = Path::new(&info.name).file_name().and_then(|n| n.to_str());
            let (_new_entry, new_xap) = session.stage_resource(bytes, hint);
            resource_map.insert(format!("xap:{}", info.name), new_xap);
        }
    }
    let imported_resources = resource_map.len();

    let src_doc = opened.doc();
    let mut inserted_ids = Vec::new();
    let mut total_topics = 0usize;
    let mut total_rels = 0usize;

    for (s_i, src_sheet) in src_doc.sheets().iter().enumerate() {
        let mut key_map = std::collections::HashMap::new();
        let mut id_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut new_key_by_old_id: std::collections::HashMap<String, TopicKey> =
            std::collections::HashMap::new();
        let mut pending_topic_links: Vec<(TopicKey, String)> = Vec::new();

        for old_key in src_doc.walk(src_sheet.root) {
            let Some(orig) = src_doc.topic(old_key) else {
                continue;
            };
            let mut copy = Topic::new(String::new(), orig.title.clone());
            copy.folded = orig.folded;
            copy.structure = orig.structure.clone();
            copy.extra = orig.extra.clone();
            // 重写主题内部的 xap:resources/... 资源路径；xmind:#<id> 等新 ID 全部生成后再映射
            if let Some(src) = copy
                .extra
                .get("image")
                .and_then(|v| v.get("src"))
                .and_then(Value::as_str)
                .and_then(|s| resource_map.get(s))
                .cloned()
                && let Some(img_obj) = copy.extra.get_mut("image").and_then(Value::as_object_mut)
            {
                img_obj.insert("src".into(), json!(src));
            }
            let mut deferred_target_id = None;
            if let Some(href) = copy
                .extra
                .get("href")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                if let Some(mapped) = resource_map.get(&href) {
                    copy.extra.insert("href".into(), json!(mapped));
                } else if let Some(target_id) = href.strip_prefix("xmind:#") {
                    deferred_target_id = Some(target_id.to_string());
                }
            }

            let new_key = session.new_detached(copy)?;
            if let Some(real_id) = session.doc().topic(new_key).map(|t| t.id.clone()) {
                id_map.insert(orig.id.clone(), real_id);
            }
            if let Some(tid) = deferred_target_id {
                pending_topic_links.push((new_key, tid));
            }
            key_map.insert(old_key, new_key);
            new_key_by_old_id.insert(orig.id.clone(), new_key);
            if let Some(old_parent) = orig.parent()
                && let Some(&new_parent) = key_map.get(&old_parent)
            {
                session.link_detached(new_parent, new_key)?;
            }
            total_topics += 1;
        }
        let Some(&new_root) = key_map.get(&src_sheet.root) else {
            continue;
        };
        let new_id = session.fresh_id();
        let sheet_title = if s_i == 0 {
            text(args, "title")
                .map(str::to_string)
                .or_else(|| src_sheet.title.clone())
        } else {
            src_sheet.title.clone()
        };
        let mut sheet_extra_map = src_sheet.extra.clone();
        let raw_rels = sheet_extra_map
            .remove("relationships")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();

        let insert_idx = session.doc().sheets().len();
        session.apply(Op::InsertSheet {
            index: insert_idx,
            sheet: Box::new(Sheet {
                id: new_id.clone(),
                title: sheet_title,
                root: new_root,
                extra: sheet_extra_map,
            }),
        })?;

        for (new_key, old_target_id) in pending_topic_links {
            if let Some(new_target) = id_map.get(&old_target_id) {
                let _ = set_field(
                    session,
                    Owner::Topic(new_key),
                    "href",
                    Some(json!(format!("xmind:#{new_target}"))),
                )?;
            }
        }

        // 重映射并还原画布关系线，同时对关系端点设置 pinned
        let mut mapped_rels = Vec::new();
        for rel in raw_rels {
            let Some(mut obj) = rel.as_object().cloned() else {
                continue;
            };
            let end1 = obj
                .get("end1Id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let end2 = obj
                .get("end2Id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let (Some(new_e1), Some(new_e2)) = (id_map.get(&end1), id_map.get(&end2)) else {
                continue;
            };
            obj.insert("id".into(), json!(session.fresh_id()));
            obj.insert("end1Id".into(), json!(new_e1));
            obj.insert("end2Id".into(), json!(new_e2));
            if let Some(&k1) = new_key_by_old_id.get(&end1) {
                session.apply(Op::SetPinned {
                    topic: k1,
                    pinned: true,
                })?;
            }
            if let Some(&k2) = new_key_by_old_id.get(&end2) {
                session.apply(Op::SetPinned {
                    topic: k2,
                    pinned: true,
                })?;
            }
            mapped_rels.push(Value::Object(obj));
        }
        if !mapped_rels.is_empty() {
            total_rels += mapped_rels.len();
            session.apply(Op::SetRelationshipList {
                sheet: insert_idx,
                value: Some(Value::Array(mapped_rels)),
            })?;
        }

        inserted_ids.push(new_id);
    }

    Ok(json!({
        "path": path_str,
        "sheets": inserted_ids,
        "topics": total_topics,
        "importedResources": imported_resources,
        "relationships": total_rels,
    }))
}

/// 7. `import.dragFile`：拖入本地文件成为子主题的文件链接或真实嵌入包内附件（可撤销）。
pub(super) fn drag_file(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    const MAX_DRAG_ATTACHMENT_BYTES: u64 = 64 * 1024 * 1024;
    let parent_key = required_topic(session, args, "parent")?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let mode = text(args, "mode").unwrap_or("link");
    if !matches!(mode, "link" | "attachment") {
        return Err(CommandError::BadArgs(
            "mode 仅支持 link 或 attachment".into(),
        ));
    }
    let path = Path::new(path_str);
    let default_title = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("文件")
        .to_string();
    let title = text(args, "title")
        .map(str::to_string)
        .unwrap_or_else(|| default_title.clone());

    let (uri, entry_path, embedded, size_bytes) = if mode == "attachment" && path.is_file() {
        let meta = std::fs::metadata(path)?;
        if meta.len() > MAX_DRAG_ATTACHMENT_BYTES {
            return Err(CommandError::BadArgs(format!(
                "拖入附件过大（{} 字节），超过单文件上限 {MAX_DRAG_ATTACHMENT_BYTES} 字节",
                meta.len()
            )));
        }
        let bytes = std::fs::read(path)?;
        let size = bytes.len() as u64;
        let (entry, xap_uri) = session.stage_resource(bytes, Some(&default_title));
        (xap_uri, Some(entry), true, Some(size))
    } else {
        (normalize_file_uri(path_str, false)?, None, false, None)
    };

    let len = session
        .doc()
        .topic(parent_key)
        .map_or(0, |t| t.children().len());
    let (new_key, new_id) = session.new_topic(title.clone())?;
    session.apply(Op::Attach {
        topic: new_key,
        parent: parent_key,
        index: len,
    })?;
    set_field(
        session,
        Owner::Topic(new_key),
        "href",
        Some(Value::String(uri.clone())),
    )?;
    if mode == "attachment" {
        let mut meta = Map::new();
        meta.insert("kind".into(), json!("attachment"));
        meta.insert("sourcePath".into(), json!(path_str));
        meta.insert("embedded".into(), json!(embedded));
        if let Some(ref entry) = entry_path {
            meta.insert("entry".into(), json!(entry));
        }
        if let Some(size) = size_bytes {
            meta.insert("size".into(), json!(size));
        }
        set_field(
            session,
            Owner::Topic(new_key),
            "fileAttachmentMeta",
            Some(Value::Object(meta)),
        )?;
        if embedded {
            super::fields::set_extension(
                session,
                Owner::Topic(new_key),
                "org.xmind.ui.attachment",
                Some(json!({
                    "name": default_title,
                    "size": size_bytes.unwrap_or(0),
                    "sourcePath": path_str,
                    "resource": uri,
                    "entry": entry_path,
                    "embedded": true,
                })),
            )?;
        }
    }

    Ok(json!({
        "id": new_id,
        "title": title,
        "href": uri,
        "entry": entry_path,
        "bytes": size_bytes,
        "embedded": embedded,
        "mode": mode,
    }))
}

/// 8. `import.dragFolder`：拖入本地文件夹成为子主题的文件夹链接（可撤销）。
pub(super) fn drag_folder(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent_key = required_topic(session, args, "parent")?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    // 拖放的是真实目录：不存在或非目录的路径明确拒绝，不产出悬空链接。
    let fs_path = Path::new(path_str.strip_prefix("file://").unwrap_or(path_str));
    match fs_path.try_exists() {
        Ok(true) if fs_path.is_dir() => {}
        Ok(true) => {
            return Err(CommandError::BadArgs(format!(
                "{} 是文件不是文件夹；普通文件请用 import.dragFile",
                fs_path.display()
            )));
        }
        Ok(false) => {
            return Err(CommandError::BadArgs(format!(
                "文件夹 {} 不存在",
                fs_path.display()
            )));
        }
        Err(e) => {
            return Err(CommandError::BadArgs(format!(
                "无法确认文件夹 {}：{e}",
                fs_path.display()
            )));
        }
    }
    let uri = normalize_file_uri(path_str, true)?;
    let default_title = Path::new(path_str)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("文件夹")
        .to_string();
    let title = text(args, "title")
        .map(str::to_string)
        .unwrap_or(default_title);

    let len = session
        .doc()
        .topic(parent_key)
        .map_or(0, |t| t.children().len());
    let (new_key, new_id) = session.new_topic(title.clone())?;
    session.apply(Op::Attach {
        topic: new_key,
        parent: parent_key,
        index: len,
    })?;
    set_field(
        session,
        Owner::Topic(new_key),
        "href",
        Some(Value::String(uri.clone())),
    )?;

    Ok(json!({
        "id": new_id,
        "title": title,
        "href": uri,
    }))
}

/// 9. `import.pasteContent`：粘贴外部缩进文本或图片生成主题子树（一步撤销）。
pub(super) fn paste_content(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent_key = required_topic(session, args, "parent")?;
    let raw_text = text(args, "text");
    let image_src = text(args, "image");
    if raw_text.is_none() && image_src.is_none() {
        return Err(CommandError::BadArgs("text 和 image 至少提供一个".into()));
    }

    let mut created_ids = Vec::new();
    if let Some(content) = raw_text {
        // 解析按缩进分层的文本行（Tab 或 2 空格为一级）
        let mut stack: Vec<(usize, TopicKey)> = vec![(0, parent_key)];
        for raw_line in content.lines() {
            let trimmed_end = raw_line.trim_end();
            if trimmed_end.trim().is_empty() {
                continue;
            }
            let mut indent_spaces = 0usize;
            for ch in trimmed_end.chars() {
                if ch == '\t' {
                    indent_spaces += 2;
                } else if ch == ' ' {
                    indent_spaces += 1;
                } else {
                    break;
                }
            }
            let level = (indent_spaces / 2) + 1;
            let cleaned = trimmed_end
                .trim_start()
                .trim_start_matches("- ")
                .trim_start_matches("* ")
                .trim()
                .to_string();
            if cleaned.is_empty() {
                continue;
            }
            while stack.len() > 1 && stack.last().is_some_and(|(l, _)| *l >= level) {
                stack.pop();
            }
            let target_parent = stack.last().map_or(parent_key, |(_, k)| *k);
            let idx = session
                .doc()
                .topic(target_parent)
                .map_or(0, |t| t.children().len());
            let (k, id) = session.new_topic(cleaned)?;
            session.apply(Op::Attach {
                topic: k,
                parent: target_parent,
                index: idx,
            })?;
            created_ids.push(id);
            stack.push((level, k));
        }
    }

    if let Some(src) = image_src.filter(|s| !s.trim().is_empty()) {
        let target = if let Some(first_id) = created_ids.first()
            && let Some(k) = session.doc().find(first_id)
        {
            k
        } else {
            let idx = session
                .doc()
                .topic(parent_key)
                .map_or(0, |t| t.children().len());
            let (k, id) = session.new_topic("粘贴图片".into())?;
            session.apply(Op::Attach {
                topic: k,
                parent: parent_key,
                index: idx,
            })?;
            created_ids.push(id);
            k
        };
        set_field(
            session,
            Owner::Topic(target),
            "image",
            Some(json!({ "src": src.trim() })),
        )?;
    }

    if created_ids.is_empty() {
        return Err(CommandError::BadArgs("粘贴内容为空，未生成主题".into()));
    }

    Ok(json!({
        "parent": id_of(session, parent_key),
        "created": created_ids,
        "count": created_ids.len(),
    }))
}

/// 10. `export.customTheme`：导出当前画布风格为 `.xtheme` JSON 文件。
pub(super) fn export_custom_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xtheme"))
    {
        return Err(CommandError::BadArgs(
            "自定义风格导出路径必须以 .xtheme 结尾".into(),
        ));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let idx = sheet(session, args)?;
    let page = &session.doc().sheets()[idx];
    let theme_obj = page
        .extra
        .get("theme")
        .cloned()
        .unwrap_or_else(|| json!({ "map": { "properties": { "svg:fill": "#FFFFFF" } } }));
    let title = text(args, "title")
        .map(str::to_string)
        .or_else(|| page.title.clone())
        .unwrap_or_else(|| "自定义风格".into());
    let payload = json!({
        "id": session.fresh_id(),
        "title": title,
        "version": 1,
        "theme": theme_obj,
    });
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| CommandError::Internal(format!("序列化风格失败：{e}")))?;
    write_export(path, &bytes, overwrite)?;
    let classes = payload["theme"].as_object().map_or(0, Map::len);
    Ok(json!({
        "path": path_str,
        "sheetIndex": idx,
        "title": title,
        "classes": classes,
        "bytes": bytes.len(),
    }))
}
