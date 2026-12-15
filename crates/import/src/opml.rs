//! OPML 导入（OPML 2.0 公开规范）。
//!
//! - `body` 下的 `outline` 元素按嵌套成为主题，标题取 `text` 属性，没有时取 `title`；
//! - `_note` 属性成为备注。这是一些大纲软件通用的扩展写法，不在 OPML 规范里，
//!   原版是否这样读写未经原版确认；
//! - `body` 下只有一个 `outline` 时它是中心主题，否则用 `head/title`（没有时用文件名）
//!   作中心主题；
//! - 其他属性（`type`、`url`、`created` 等）和非 `outline` 元素不转换，按名称计数。

use crate::xml::{document, name};
use crate::{Builder, ImportError, Outline, decode, is_web_link};
use std::collections::HashMap;

pub fn parse(bytes: &[u8], fallback_title: &str) -> Result<Outline, ImportError> {
    let text = decode(bytes)?;
    let doc = document(text)?;
    let root = doc.root_element();
    if name(&root) != "opml" {
        return Err(ImportError::Malformed(format!(
            "根元素是 <{}>，不是 <opml>",
            name(&root)
        )));
    }
    let title = root
        .children()
        .find(|n| n.is_element() && name(n) == "head")
        .and_then(|head| {
            head.children()
                .find(|n| n.is_element() && name(n) == "title")
        })
        .and_then(|t| t.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let body = root
        .children()
        .find(|n| n.is_element() && name(n) == "body")
        .ok_or_else(|| ImportError::Malformed("缺少 <body>".into()))?;

    let mut b = Builder::new();
    let mut index_of: HashMap<roxmltree::NodeId, usize> = HashMap::new();
    index_of.insert(body.id(), 0);
    // descendants 按文档顺序（先序）遍历，父元素总在子元素之前处理。
    for node in body.descendants().skip(1).filter(|n| n.is_element()) {
        let parent = node
            .parent_element()
            .and_then(|p| index_of.get(&p.id()).copied());
        let Some(parent) = parent.filter(|_| name(&node) == "outline") else {
            if index_of.contains_key(&node.parent_element().map_or(body.id(), |p| p.id())) {
                b.skip(name(&node));
            }
            continue;
        };
        let title = node
            .attribute("text")
            .or_else(|| node.attribute("title"))
            .unwrap_or_default();
        let index = b.push(parent, title.to_string())?;
        index_of.insert(node.id(), index);
        for attribute in node.attributes() {
            match attribute.name() {
                "text" => {}
                "title" if node.attribute("text").is_none() => {}
                "_note" => {
                    let note = attribute.value();
                    if !note.trim().is_empty()
                        && let Some(n) = b.node_mut(index)
                    {
                        n.note = Some(note.to_string());
                    }
                }
                "url" | "htmlUrl" if is_web_link(attribute.value()) => {
                    // 链接型条目（type="link"）的网址当作网页链接。未经原版确认。
                    if let Some(n) = b.node_mut(index)
                        && n.link.is_none()
                    {
                        n.link = Some(attribute.value().trim().to_string());
                    }
                }
                other => b.skip(format!("@{other}")),
            }
        }
    }
    Ok(b.finish(title, fallback_title))
}
