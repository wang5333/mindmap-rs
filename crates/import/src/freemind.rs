//! FreeMind `.mm` 导入（FreeMind 公开的 XML 格式，Freeplane 也用它）。
//!
//! - `map` 下的 `node` 元素按嵌套成为主题；
//! - 标题取 `TEXT` 属性；没有时取 `<richcontent TYPE="NODE">` 里 HTML 的纯文本；
//! - `<richcontent TYPE="NOTE">` 转成纯文本备注（格式不保留）；
//! - `FOLDED="true"` 折叠；`LINK` 是网页链接（http、https、mailto）时成为链接，
//!   其他链接（本地文件、`#ID` 跳转）不转换；
//! - 图标、字体、颜色、云、连线、属性表等不转换，按元素名或 `@属性名` 计数。
//!
//! 这是本软件自定的对应关系，原版的 FreeMind 导入怎样处理这些内容未经原版确认。

use crate::xml::{document, html_text, name};
use crate::{Builder, ImportError, Outline, decode, is_web_link};
use std::collections::HashMap;

/// 读了但不需要转换的属性：时间戳由本软件重新生成。
/// ID 保留用于 arrowlink 关系线端点解析（P1 #39），不再直接忽略。
const IGNORED_ATTRIBUTES: [&str; 2] = ["CREATED", "MODIFIED"];

pub fn parse(bytes: &[u8], fallback_title: &str) -> Result<Outline, ImportError> {
    let text = decode(bytes)?;
    let doc = document(text)?;
    let map = doc.root_element();
    if name(&map) != "map" {
        return Err(ImportError::Malformed(format!(
            "根元素是 <{}>，不是 <map>",
            name(&map)
        )));
    }

    let mut b = Builder::new();
    let mut index_of: HashMap<roxmltree::NodeId, usize> = HashMap::new();
    index_of.insert(map.id(), 0);
    let mut outline_ids: HashMap<String, usize> = HashMap::new();
    let mut pending_links: Vec<(usize, String)> = Vec::new();
    for node in map.descendants().skip(1).filter(|n| n.is_element()) {
        let Some(parent) = node
            .parent_element()
            .and_then(|p| index_of.get(&p.id()).copied())
        else {
            continue;
        };
        match name(&node) {
            "node" => {}
            // richcontent 在处理它所属的 node 时读取。
            "richcontent" if parent != 0 => continue,
            // arrowlink 在处理它所属的 node 时收集（不在此计数为未转换内容）。
            "arrowlink" => continue,
            other => {
                b.skip(other);
                continue;
            }
        }
        let rich = |kind: &str| {
            node.children().find(|c| {
                c.is_element()
                    && name(c) == "richcontent"
                    && c.attribute("TYPE")
                        .is_some_and(|t| t.eq_ignore_ascii_case(kind))
            })
        };
        let title = match node.attribute("TEXT") {
            Some(text) => text.to_string(),
            None => rich("NODE").map(html_text).unwrap_or_default(),
        };
        let index = b.push(parent, title)?;
        index_of.insert(node.id(), index);
        let note = rich("NOTE").map(html_text).filter(|t| !t.is_empty());
        // Freeplane 的「详情」文字。
        if rich("DETAILS").is_some() {
            b.skip("richcontent DETAILS");
        }
        let mut link = None;
        let mut folded = false;
        let mut id_attr: Option<String> = None;
        for attribute in node.attributes() {
            match attribute.name() {
                "TEXT" => {}
                "ID" => id_attr = Some(attribute.value().to_string()),
                "FOLDED" => folded = attribute.value().eq_ignore_ascii_case("true"),
                "LINK" if is_web_link(attribute.value()) => {
                    link = Some(attribute.value().trim().to_string());
                }
                "LINK" => b.skip("@LINK（非网页链接）"),
                other if IGNORED_ATTRIBUTES.contains(&other) => {}
                other => b.skip(format!("@{other}")),
            }
        }
        if let Some(n) = b.node_mut(index) {
            n.note = note;
            n.link = link;
            n.folded = folded;
        }
        // arrowlink 关系线：ID 索引 + 目标引用两趟收集（目标可能在引用之后定义）。
        if let Some(id) = id_attr {
            outline_ids.insert(id, index);
        }
        for link_node in node
            .children()
            .filter(|c| c.is_element() && name(c) == "arrowlink")
        {
            let target = link_node
                .attribute("DESTINATION")
                .or_else(|| link_node.attribute("destination"))
                .map(str::to_string);
            match target {
                Some(t) => pending_links.push((index, t)),
                None => b.skip("arrowlink（缺 DESTINATION）"),
            }
        }
    }
    for (from, target) in pending_links {
        match outline_ids.get(&target) {
            Some(&to) if to == from => b.skip("arrowlink（指向自身的自环，关系线不支持）"),
            Some(&to) => b.relationship(from, to),
            None => b.skip(format!("arrowlink 未解析目标 {target}")),
        }
    }
    Ok(b.finish(None, fallback_title))
}
