//! MindManager `.mmap` 的内容 XML（`Document.xml`）解析。
//!
//! 已知要点（未经原版样本确认，按公开结构和社区样本宽容解析）：
//! - 根为 `Map`，下含 `OneTopic`（其内一个 `Topic` 为中心主题）；
//! - `Topic` 的文本在 `Text` 元素的 `PlainText` 属性；子主题在
//!   `SubTopics` 元素内嵌套 `Topic`；
//! - 节点标识为 `Topic` 的 `OId` 属性；
//! - 跨主题关系线在 `Relationships`/`Relationship` 元素，端点引用形如
//!   `Relationships/Relationship/ConnectionGroup/Connection[@Object1OId/@Object2OId]`
//!   或直接 `@StartOId/@EndOId`——形态多样，宽容试探；
//! - 备注在 `Notes/NotesXhtmlData`（XHTML 转纯文本），超链接在 `Hyperlink/@Url`。
//!
//! 命名空间前缀（ap/cor/mm 等）按本地名匹配。未识别元素计数进 skipped。

use crate::xml::{document, html_text, name};
use crate::{Builder, ImportError, Outline, decode};
use std::collections::BTreeMap;

pub fn parse(bytes: &[u8], fallback_title: &str) -> Result<Outline, ImportError> {
    let text = decode(bytes)?;
    let doc = document(text)?;
    let root = doc.root_element();
    let root_name = name(&root);
    if root_name != "Map" && root_name != "Document" {
        return Err(ImportError::Malformed(format!(
            "根元素是 <{root_name}>，不是 MindManager 的 <Map>"
        )));
    }

    let mut b = Builder::new();
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();

    // 找中心主题：OneTopic/Topic 直挂、或根下第一个 Topic。
    let mut root_topic = None;
    for child in root.children().filter(|n| n.is_element()) {
        match name(&child) {
            "OneTopic" => {
                root_topic = child
                    .children()
                    .find(|n| n.is_element() && name(n) == "Topic");
            }
            "Topic" if root_topic.is_none() => root_topic = Some(child),
            _ => {}
        }
    }
    let Some(root_topic) = root_topic else {
        return Err(ImportError::Malformed(
            "MindManager 文档中没有找到 Topic 主题树".into(),
        ));
    };

    // 显式栈遍历（crate 规则：不用递归）；倒序压栈保持文件顺序。
    let mut stack: Vec<(usize, roxmltree::Node<'_, '_>)> = vec![(0, root_topic)];
    while let Some((parent, topic)) = stack.pop() {
        let mut children: Vec<roxmltree::Node<'_, '_>> = Vec::new();
        let index = walk_topic(&mut b, &mut ids, parent, &topic, &mut children)?;
        for child in children.into_iter().rev() {
            stack.push((index, child));
        }
    }

    // 关系线：扫整棵树里的 Relationship 元素，多种端点形态宽容试探。
    for elem in root.descendants().filter(|n| n.is_element()) {
        if name(&elem) != "Relationship" {
            continue;
        }
        let mut endpoints: Vec<String> = Vec::new();
        // 形态一：Connection 子元素的 Object1OId/Object2OId
        for conn in elem
            .descendants()
            .filter(|n| n.is_element() && name(n) == "Connection")
        {
            for attr in ["Object1OId", "Object2OId", "ObjectOId", "OId"] {
                if let Some(v) = conn.attribute(attr) {
                    endpoints.push(v.to_string());
                }
            }
        }
        // 形态二：Relationship 自身的 Start/End 引用属性
        for attr in [
            "StartOId",
            "EndOId",
            "Object1OId",
            "Object2OId",
            "Topic1OId",
            "Topic2OId",
        ] {
            if let Some(v) = elem.attribute(attr) {
                endpoints.push(v.to_string());
            }
        }
        endpoints.dedup();
        if endpoints.len() == 2 {
            match (ids.get(&endpoints[0]), ids.get(&endpoints[1])) {
                (Some(&a), Some(&z)) => b.relationship(a, z),
                _ => b.skip("Relationship 未解析端点"),
            }
        } else if !endpoints.is_empty() {
            b.skip("Relationship（端点形态未识别）");
        } else {
            b.skip("Relationship（无端点引用）");
        }
    }

    Ok(b.finish(None, fallback_title))
}

fn walk_topic<'a, 'input>(
    b: &mut Builder,
    ids: &mut BTreeMap<String, usize>,
    parent: usize,
    topic: &roxmltree::Node<'a, 'input>,
    children_out: &mut Vec<roxmltree::Node<'a, 'input>>,
) -> Result<usize, ImportError> {
    // 标题：Text/@PlainText（或直接 @PlainText）
    let title = topic
        .children()
        .find(|n| n.is_element() && name(n) == "Text")
        .and_then(|t| t.attribute("PlainText").or_else(|| t.attribute("Text")))
        .or_else(|| topic.attribute("PlainText"))
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let index = b.push(parent, title)?;
    if let Some(oid) = topic.attribute("OId") {
        ids.insert(oid.to_string(), index);
    }
    // 备注：Notes/NotesXhtmlData（XHTML）
    for elem in topic.descendants().filter(|n| n.is_element()) {
        if name(&elem) == "NotesXhtmlData" {
            let text_out = html_text(elem);
            if !text_out.is_empty() {
                b.note_line(index, text_out);
            }
            break;
        }
    }
    // 超链接
    for elem in topic.children().filter(|n| n.is_element()) {
        if name(&elem) == "Hyperlink"
            && let Some(url) = elem.attribute("Url").or_else(|| elem.attribute("Href"))
            && crate::is_web_link(url)
            && let Some(n) = b.node_mut(index)
        {
            n.link = Some(url.trim().to_string());
        }
    }
    // 子主题：SubTopics 内的 Topic（收集给显式栈，不递归）
    for elem in topic.children().filter(|n| n.is_element()) {
        if name(&elem) == "SubTopics" {
            for sub in elem
                .children()
                .filter(|n| n.is_element() && name(n) == "Topic")
            {
                children_out.push(sub);
            }
        }
    }
    Ok(index)
}
