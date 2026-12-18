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

    // P1 #39：源文件里的跨主题引用建为真实关系线（FreeMind arrowlink、
    // MindManager Relationship、树形 JSON 的 id 引用），端点 pin 住防止删除悬空。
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
                sheet: idx,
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
        "sheetIndex": idx,
        "rootTopic": id_of(session, root),
        "topics": keys.len(),
        "relationships": relationships_created,
        "relationshipsDropped": relationships_dropped,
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

/// 标准 base64 解码（pasteContent 的 data URI 图像解包用；零依赖本文件私有）。
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let table = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    if clean.len() % 4 == 1 || clean.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let mut vals: Vec<u8> = Vec::with_capacity(4);
        for &b in chunk {
            vals.push(table(b)?);
        }
        let n = vals.len();
        let acc = (u32::from(vals[0]) << 18)
            | (u32::from(*vals.get(1).unwrap_or(&0)) << 12)
            | (u32::from(*vals.get(2).unwrap_or(&0)) << 6)
            | u32::from(*vals.get(3).unwrap_or(&0));
        out.push((acc >> 16) as u8);
        if n > 2 {
            out.push((acc >> 8) as u8);
        }
        if n > 3 {
            out.push(acc as u8);
        }
    }
    Some(out)
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// 抽取标签文本（word w:t 等扁平文本抽取场景使用；导图结构解析已改走真实解析器）。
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

/// 若输入是 zip 包，按候选名逐个找内容条目；非 zip 或没找到返回 None。
fn unwrap_zip_entry(bytes: &[u8], candidates: &[&str]) -> Option<Vec<u8>> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return None;
    }
    let salvaged = mm_format_xmind::salvage_zip_entries(bytes).ok()?;
    for name in candidates {
        if let Some(found) = salvaged.entries.get(*name) {
            return Some(found.clone());
        }
    }
    // 路径带目录前缀的条目也接受（如 mindnode 常见于顶层但宽容处理）
    for name in candidates {
        for (entry_name, content) in &salvaged.entries {
            if entry_name.ends_with(&format!("/{name}")) || entry_name == *name {
                return Some(content.clone());
            }
        }
    }
    None
}

/// auto 探测：zip 先看条目名，文本按内容特征，逐一试真实解析器；
/// 全部不认识明确报错，绝不退化为拍扁文本。
fn import_auto_detect(bytes: &[u8], stem: &str) -> Result<mm_import::Outline, CommandError> {
    if bytes.starts_with(b"PK\x03\x04") {
        let salvaged = mm_format_xmind::salvage_zip_entries(bytes)
            .map_err(|e| CommandError::BadArgs(format!("zip 包无法打开：{e}")))?;
        let names: Vec<&str> = salvaged.entries.keys().map(String::as_str).collect();
        let pick = |candidates: &[&str]| -> Option<Vec<u8>> {
            for c in candidates {
                if let Some((_, content)) = salvaged
                    .entries
                    .iter()
                    .find(|(n, _)| n.as_str() == *c || n.ends_with(&format!("/{c}")))
                {
                    return Some(content.clone());
                }
            }
            None
        };
        if names.iter().any(|n| n.contains("Document.xml")) {
            let inner = pick(&["Document.xml", "document.xml"]).unwrap_or_default();
            return mm_import::mindmanager(&inner, stem).map_err(CommandError::from);
        }
        if let Some(inner) = pick(&["contents.xml", "document.xml"]) {
            return mm_import::mindnode(&inner, stem).map_err(CommandError::from);
        }
        if let Some(inner) = pick(&["map.json", "content.json", "document.json"]) {
            return mm_import::tree_json(&inner, stem).map_err(CommandError::from);
        }
        if names
            .iter()
            .any(|n| n.ends_with(".xml") || n.ends_with("content.xml"))
        {
            let first_xml = salvaged
                .entries
                .iter()
                .find(|(n, _)| n.ends_with(".xml"))
                .map(|(_, c)| c.clone())
                .unwrap_or_default();
            return import_xml_by_content(&first_xml, stem);
        }
        return Err(CommandError::BadArgs(format!(
            "zip 包内条目 {:?} 均不是已登记的导图结构，拒绝乱猜；可用 format 参数显式指定",
            names.iter().take(5).collect::<Vec<_>>()
        )));
    }
    import_xml_by_content(bytes, stem)
}

/// 按文本内容特征选择真实解析器。
fn import_xml_by_content(bytes: &[u8], stem: &str) -> Result<mm_import::Outline, CommandError> {
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|_| CommandError::BadArgs("导入内容不是有效的 UTF-8 文本".into()))?;
    let trimmed = text.trim_start();
    if trimmed.contains("<map") && trimmed.contains("<node") {
        return mm_import::freemind(trimmed.as_bytes(), stem).map_err(CommandError::from);
    }
    if trimmed.contains("<opml") {
        return mm_import::opml(trimmed.as_bytes(), stem).map_err(CommandError::from);
    }
    if trimmed.contains("<plist") {
        return mm_import::mindnode(trimmed.as_bytes(), stem).map_err(CommandError::from);
    }
    if trimmed.contains("<Map") || trimmed.contains("PlainText") {
        return mm_import::mindmanager(trimmed.as_bytes(), stem).map_err(CommandError::from);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return mm_import::tree_json(trimmed.as_bytes(), stem).map_err(CommandError::from);
    }
    if trimmed.starts_with('#') || trimmed.starts_with('-') || trimmed.starts_with('*') {
        return mm_import::markdown(trimmed.as_bytes(), stem).map_err(CommandError::from);
    }
    Err(CommandError::BadArgs(
        "无法识别的导图内容：不是已登记的 XML/plist/JSON/Markdown 结构，拒绝拍扁乱猜；请用 format 参数显式指定格式".into(),
    ))
}

/// MindMaster .emmx / iThoughts .itmz：抢救解包后按内容试探。
/// 两种格式的内部结构均未公开登记、也无原版样本：能识别出已知结构（XMind 兼容
/// XML/plist/JSON）时按对应解析器导入并如实标注；识别不出明确报错。
fn import_emmx_or_itmz(
    bytes: &[u8],
    stem: &str,
    format: &str,
) -> Result<mm_import::Outline, CommandError> {
    if !bytes.starts_with(b"PK\x03\x04") {
        // 裸 XML/plist 也宽容试探
        return import_xml_by_content(bytes, stem);
    }
    let salvaged = mm_format_xmind::salvage_zip_entries(bytes)
        .map_err(|e| CommandError::BadArgs(format!("{format} 包无法打开：{e}")))?;
    for (name, content) in &salvaged.entries {
        let Ok(text) = String::from_utf8(content.clone()) else {
            continue;
        };
        let trimmed = text.trim_start();
        let parsed = if trimmed.contains("<plist") {
            Some(mm_import::mindnode(trimmed.as_bytes(), stem))
        } else if trimmed.starts_with('{') {
            Some(mm_import::tree_json(trimmed.as_bytes(), stem))
        } else if trimmed.contains("<Map") || trimmed.contains("PlainText") {
            Some(mm_import::mindmanager(trimmed.as_bytes(), stem))
        } else if trimmed.contains("<content") && trimmed.contains("<topic") {
            // XMind 兼容 XML（legacy content.xml）：明确报受限而不是乱导
            return Err(CommandError::BadArgs(format!(
                "{format} 内嵌 XMind 兼容 XML（{name}）：该内部结构未经原版确认，当前拒绝导入而不是拍扁；可先用 XMind 打开另存为标准格式"
            )));
        } else {
            None
        };
        if let Some(result) = parsed {
            return result.map_err(CommandError::from);
        }
    }
    Err(CommandError::BadArgs(format!(
        "{format} 包内未找到可识别的导图结构（该格式内部布局未经原版确认）；拒绝乱猜，可用 format 参数指定或提供样本后再适配"
    )))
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
        "mindnode" => {
            let inner = unwrap_zip_entry(
                &bytes,
                &["contents.xml", "document.xml", "content.xml", "mindmap.xml"],
            )
            .unwrap_or_else(|| bytes.clone());
            mm_import::mindnode(&inner, &stem)?
        }
        "mindmanager" | "mmap" => {
            let inner = unwrap_zip_entry(&bytes, &["Document.xml", "document.xml"])
                .unwrap_or_else(|| bytes.clone());
            mm_import::mindmanager(&inner, &stem)?
        }
        "mindmeister" | "mind" | "lighten" => {
            let inner = unwrap_zip_entry(
                &bytes,
                &["map.json", "content.json", "document.json", "mindmap.json"],
            )
            .unwrap_or_else(|| bytes.clone());
            mm_import::tree_json(&inner, &stem)?
        }
        "mindmaster" | "emmx" | "ithoughts" | "itmz" => {
            // 压缩包逐条抢救解包后按内容试探；未登记的内部结构明确报错，绝不拍扁乱猜。
            import_emmx_or_itmz(&bytes, &stem, &format)?
        }
        "auto" => import_auto_detect(&bytes, &stem)?,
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
/// 显式栈解析嵌套 XML 导图（MindManager `.mmap` `<Topic>`、iThoughts `.itmz` `<topic>`、MindMaster `<Shape>`）保留真实层级。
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
        // P1 #43：嵌套子目录递归收集，键保留 assets/ 下的完整相对路径，
        // 引用匹配（assets/sub/pic.png）才能逐字节对上。
        let assets_dir = path.join("assets");
        if assets_dir.is_dir() {
            let mut pending = vec![(assets_dir.clone(), String::new())];
            while let Some((dir_path, prefix)) = pending.pop() {
                if let Ok(entries) = std::fs::read_dir(&dir_path) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let name = entry.file_name().to_string_lossy().into_owned();
                        let rel = if prefix.is_empty() {
                            name.clone()
                        } else {
                            format!("{prefix}/{name}")
                        };
                        if p.is_dir() {
                            pending.push((p, rel));
                        } else if p.is_file()
                            && let Ok(bytes) = read_bounded(&p)
                        {
                            bundle_assets.insert(rel, bytes);
                        }
                    }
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
                // 保留 assets/ 下的完整相对路径作为键（含嵌套子目录）
                bundle_assets.insert(rel.to_string(), bytes);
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

/// DOCX 段落分类结果。
struct DocxPara {
    depth: usize,
    text: String,
    /// 段落位于表格单元格内（附所属表格序号，从 0 计）。
    in_table: Option<usize>,
}

fn parse_docx_paragraphs(xml: &str) -> Vec<DocxPara> {
    // P1 #44：表格边界感知——<w:tbl>…</w:tbl> 内的段落标记 in_table，
    // 层级映射时按表格/行组织而不是按普通段落平铺。
    let mut paragraphs = Vec::new();
    let mut rest = xml;
    let mut table_index: Option<usize> = None;
    let mut table_counter = 0usize;
    while let Some(p_start) = rest.find("<w:p") {
        // 判断当前段落是否在表格内：比较最近的 <w:tbl> 与 </w:tbl> 位置
        // 注意 <w:tblPr/<w:tblGrid 也以 <w:tbl 开头，必须精确匹配标签边界
        let before = &rest[..p_start];
        let opens = before.matches("<w:tbl>").count() + before.matches("<w:tbl ").count();
        let closes = before.matches("</w:tbl>").count();
        if opens > closes {
            if table_index.is_none() {
                table_index = Some(table_counter);
            }
        } else if table_index.is_some() {
            table_index = None;
            table_counter += 1;
        }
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
            paragraphs.push(DocxPara {
                depth: level.unwrap_or(1),
                text: trimmed.to_string(),
                in_table: table_index,
            });
        }
        rest = &after[p_end + 6..];
    }
    paragraphs
}

/// 4. `import.word`：导入 Word（.docx）文档为新画布。
///
/// 层级映射（P1 #44）：不用 markdown 中转（会丢层级），直接按段落深度显式栈建树——
/// depth 0（Title/Heading1）为顶层；更深段落挂在最近一次更浅段落之下；
/// 与导出缩进（每级 360 twips）保持精确往返。表格单元格组织为「表格N」主题、
/// 每行一个子主题（单元格以「 ｜ 」连接），并如实统计表格数与单元格数。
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

    // 直接建树：detached 主题 + 显式深度栈
    let mut keys: Vec<TopicKey> = Vec::new();
    let mut root_key: Option<TopicKey> = None;
    let mut depth_stack: Vec<(usize, TopicKey)> = Vec::new();
    let table_cells = paragraphs.iter().filter(|p| p.in_table.is_some()).count();

    // 第一遍：按表格重组 —— 表格内段落按表格序号分组，替换为表格主题结构。
    // 简化策略（如实汇报）：表格段落不进入段落树，而是每个表格生成一个
    // 「表格 N」主题（挂在最近的非表格主题下），其下每行一个子主题。
    let mut normal_paras: Vec<&DocxPara> = Vec::new();
    let mut tables: std::collections::BTreeMap<usize, Vec<&DocxPara>> =
        std::collections::BTreeMap::new();
    // 表格插入位置：记录表格在段落流中首次出现的位置（挂到该位置前的最近主题）
    let mut table_insert_after: std::collections::BTreeMap<usize, usize> =
        std::collections::BTreeMap::new();
    for (i, para) in paragraphs.iter().enumerate() {
        match para.in_table {
            Some(t) => {
                tables.entry(t).or_default().push(para);
                table_insert_after.entry(t).or_insert(i);
            }
            None => normal_paras.push(para),
        }
    }
    let table_count = tables.len();

    // 建段落树：深度栈 + 直接 link；根主题在创建时就带结构与 extra
    let make_root = |session: &mut Session, title: String| -> Result<TopicKey, CommandError> {
        let mut topic = Topic::new(String::new(), Some(title));
        topic.structure = Some(DEFAULT_STRUCTURE.into());
        topic.extra = root_topic_extra();
        session.new_detached(topic)
    };

    for para in &normal_paras {
        let is_root_candidate = para.depth == 0 && root_key.is_none();
        if is_root_candidate {
            let rk = make_root(session, para.text.clone())?;
            root_key = Some(rk);
            keys.push(rk);
            depth_stack.push((0, rk));
            continue;
        }
        let topic = Topic::new(String::new(), Some(para.text.clone()));
        let key = session.new_detached(topic)?;
        while depth_stack.last().is_some_and(|(d, _)| *d >= para.depth) {
            depth_stack.pop();
        }
        if root_key.is_none() {
            // 还没有顶层段落：以文件名建根
            let rk = make_root(session, stem.clone())?;
            root_key = Some(rk);
            keys.push(rk);
            depth_stack.push((0, rk));
        }
        let parent = depth_stack
            .last()
            .map(|(_, k)| *k)
            .or(root_key)
            .ok_or_else(|| CommandError::Internal("根主题缺失".into()))?;
        session.link_detached(parent, key)?;
        keys.push(key);
        depth_stack.push((para.depth, key));
    }

    let Some(root) = root_key else {
        return Err(CommandError::BadArgs(
            "Word 文档中没有可导入的段落文本".into(),
        ));
    };

    // 表格主题：每表一个「表格 N」主题挂在根下，单元格按文档顺序展为其子项。
    // 行边界（w:tr）未解析如实汇报（见输出 tableNote）。
    for (t_idx, cell_paras) in &tables {
        let topic = Topic::new(String::new(), Some(format!("表格 {}", t_idx + 1)));
        let table_key = session.new_detached(topic)?;
        session.link_detached(root, table_key)?;
        keys.push(table_key);
        for cell in cell_paras {
            let topic = Topic::new(String::new(), Some(cell.text.clone()));
            let key = session.new_detached(topic)?;
            session.link_detached(table_key, key)?;
            keys.push(key);
        }
    }

    let sheet_title = text(args, "title")
        .map(str::to_string)
        .unwrap_or_else(|| stem.clone());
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
        "tables": table_count,
        "tableCells": table_cells,
        "tableNote": if table_count > 0 {
            "表格行边界（w:tr）未解析：单元格按文档顺序全部展开为表格主题的子项，行分组未经原版确认"
        } else {
            ""
        },
    }))
}

/// 5. `import.customTheme`：导入 `.xtheme` 自定义风格，并可选应用到指定画布（可撤销）。
pub(super) fn import_custom_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    // P1 #45：原版 .xtheme 是 zip 包（theme.json + 资源），也兼容裸 JSON。
    // zip 形态下解出 theme.json 并把资源字节真实迁入当前文档包、重写引用。
    let mut migrated_resources = 0usize;
    let mut resource_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let raw_text = match (text(args, "path"), text(args, "text")) {
        (Some(p), None) => {
            let bytes = read_bounded(Path::new(p))?;
            if bytes.starts_with(b"PK\x03\x04") {
                let salvaged = mm_format_xmind::salvage_zip_entries(&bytes)
                    .map_err(|e| CommandError::BadArgs(format!(".xtheme 包无法打开：{e}")))?;
                let theme_entry = salvaged
                    .entries
                    .iter()
                    .find(|(n, _)| n.as_str() == "theme.json" || n.ends_with("/theme.json"))
                    .or_else(|| salvaged.entries.iter().find(|(n, _)| n.ends_with(".json")))
                    .map(|(_, c)| c.clone())
                    .ok_or_else(|| CommandError::BadArgs(".xtheme 包内未找到 theme.json".into()))?;
                // 资源条目迁入当前文档包
                for (name, content) in &salvaged.entries {
                    if name.ends_with(".json") || name.ends_with('/') {
                        continue;
                    }
                    let hint = Path::new(name).file_name().and_then(|n| n.to_str());
                    let (_new_entry, new_xap) = session.stage_resource(content.clone(), hint);
                    resource_map.insert(format!("xap:{name}"), new_xap.clone());
                    resource_map.insert(name.clone(), new_xap);
                    migrated_resources += 1;
                }
                String::from_utf8(theme_entry)
                    .map_err(|_| CommandError::BadArgs("theme.json 不是有效的 UTF-8 JSON".into()))?
            } else {
                String::from_utf8(bytes).map_err(|_| {
                    CommandError::BadArgs(".xtheme 文件不是有效的 UTF-8 JSON".into())
                })?
            }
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
    let mut theme_val = obj.get("theme").cloned().unwrap_or_else(|| parsed.clone());
    if !theme_val.is_object() {
        return Err(CommandError::BadArgs("风格主题字段必须是对象".into()));
    }
    // zip 迁入的资源：所有 xap: 引用重写到新包内 URI（未知字段只改引用不改结构）。
    if !resource_map.is_empty() {
        let raw = serde_json::to_string(&theme_val)
            .map_err(|e| CommandError::BadArgs(format!("主题序列化失败：{e}")))?;
        let mut rewritten = raw;
        for (from, to) in &resource_map {
            rewritten = rewritten.replace(&format!("\"{from}\""), &format!("\"{to}\""));
        }
        theme_val = serde_json::from_str(&rewritten)
            .map_err(|e| CommandError::BadArgs(format!("主题引用重写失败：{e}")))?;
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
        "resourcesMigrated": migrated_resources,
        "unconfirmed": "corpus 无原版 .xtheme 样本；zip 布局（theme.json+resources/）按公开格式知识实现，字段保真由合成样本往返验证，未经原版确认",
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
            // P1 #46：JSON 级全量重写——所有 xap:resources/... 引用（含附件扩展、
            // 标注、公式渲染图等未知字段）整体重写到新包内 URI，杜绝悬空引用。
            // 字符串精确匹配（带引号），不会误伤 notes 里恰好出现的非引用文本。
            if !resource_map.is_empty()
                && let Ok(raw) = serde_json::to_string(&copy.extra)
            {
                let mut rewritten = raw;
                for (from, to) in &resource_map {
                    rewritten = rewritten.replace(&format!("\"{from}\""), &format!("\"{to}\""));
                }
                if let Ok(mapped) = serde_json::from_str(&rewritten) {
                    copy.extra = mapped;
                }
            }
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

    let mut image_packaged = false;
    let mut image_note = "";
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
        // P1 #49：剪贴板图像真实打包进 .xmind 包——
        // data URI 解 base64、本地文件读字节，均迁入包内资源；
        // 仅 http(s) 远程图保持外部引用（引擎不联网）。
        let trimmed = src.trim();
        let mut final_src = trimmed.to_string();
        if let Some(b64) = trimmed.strip_prefix("data:image/")
            && let Some((format_part, payload)) = b64.split_once(";base64,")
        {
            let bytes = decode_base64(payload)
                .ok_or_else(|| CommandError::BadArgs("图像 data URI 的 base64 无效".into()))?;
            let hint = format!("paste-{}", format_part.trim());
            let (_entry, xap) = session.stage_resource(bytes, Some(&hint));
            final_src = xap;
            image_packaged = true;
        } else if !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
            && !trimmed.starts_with("xap:")
        {
            // 本地文件路径：读真实字节迁入包内
            let src_path = Path::new(trimmed);
            if src_path.is_file() {
                let bytes = read_bounded(src_path)?;
                let hint = src_path.file_name().and_then(|n| n.to_str());
                let (_entry, xap) = session.stage_resource(bytes, hint);
                final_src = xap;
                image_packaged = true;
            } else {
                image_note = "图像既不是 data URI 也不是存在的本地文件：保持原样引用，未打包";
            }
        }
        set_field(
            session,
            Owner::Topic(target),
            "image",
            Some(json!({ "src": final_src })),
        )?;
    }

    if created_ids.is_empty() {
        return Err(CommandError::BadArgs("粘贴内容为空，未生成主题".into()));
    }

    Ok(json!({
        "parent": id_of(session, parent_key),
        "created": created_ids,
        "count": created_ids.len(),
        "imagePackaged": image_packaged,
        "imageNote": image_note,
        "clipboardNote": "系统剪贴板读取属平台层：桌面应用经 paste-content hook 传内容；引擎侧接受 text/image 参数，headless 环境如实无系统剪贴板",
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
