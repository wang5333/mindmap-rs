//! MindNode `.mindnode` 导入：文件主体是 plist XML 编码的对象树。
//!
//! 已知要点（未经原版样本确认，按 plist 通用结构宽容解析）：
//! - 主题树通常在 `mindmap`/`rootNode`/`mainMindmap` 等键下，节点是 dict，
//!   标题键常见为 `title`/`name`（或嵌套 `string`），子主题键为 `subnodes`/`children`；
//! - 节点标识常为 `nodeID`/`identifier`/`id`，交叉引用（连线）可能在 `connections`/`crossConnections`；
//! - 未识别的键不丢，按路径计数进 skipped，导入方如实汇报。
//!
//! 本实现宽容试探多种键名组合；遇到二进制 plist 或非 plist 内容明确报错。

use crate::plist_xml::PlistValue;
use crate::{Builder, ImportError, Outline, decode};
use std::collections::BTreeMap;

const TITLE_KEYS: [&str; 5] = ["title", "name", "text", "string", "content"];
const CHILD_KEYS: [&str; 6] = [
    "subnodes",
    "children",
    "nodes",
    "subtopics",
    "topics",
    "items",
];
const ID_KEYS: [&str; 4] = ["nodeID", "identifier", "id", "uid"];
const ROOT_KEYS: [&str; 6] = [
    "mindmap",
    "rootNode",
    "mainMindmap",
    "document",
    "canvas",
    "root",
];

/// 从 plist 文本解析 MindNode 导图。
pub fn parse(bytes: &[u8], fallback_title: &str) -> Result<Outline, ImportError> {
    let text = decode(bytes)?;
    let plist = crate::plist_xml::parse(text)?;
    let dict = plist
        .as_dict()
        .ok_or_else(|| ImportError::Malformed("plist 顶层不是 dict".into()))?;

    // 找主题树根：优先已知键，其次第一个含子主题结构的 dict。
    let mut root_node: Option<&PlistValue> = None;
    for key in ROOT_KEYS {
        if let Some(v) = dict.get(key) {
            let cand = unwrap_dict(v);
            if let Some(d) = cand
                && looks_like_node(d)
            {
                root_node = Some(v);
                break;
            }
        }
    }
    if root_node.is_none() {
        // 顶层自身可能就是节点（极简导出形态）
        if looks_like_node(dict) {
            root_node = None; // 用顶层 dict 自身
        }
    }
    let root_owned;
    let root = match root_node {
        Some(v) => {
            unwrap_dict(v).ok_or_else(|| ImportError::Malformed("主题树根不是 dict".into()))?
        }
        None => {
            if looks_like_node(dict) {
                dict
            } else {
                root_owned = dict.clone();
                &root_owned
            }
        }
    };

    let mut b = Builder::new();
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    // 显式栈遍历（crate 规则：不用递归）；倒序压栈保持文件顺序。
    let mut stack: Vec<(usize, &BTreeMap<String, PlistValue>)> = vec![(0, root)];
    while let Some((parent, node_dict)) = stack.pop() {
        let mut children: Vec<&BTreeMap<String, PlistValue>> = Vec::new();
        let index = walk_node(&mut b, &mut ids, parent, node_dict, &mut children)?;
        for child in children.into_iter().rev() {
            stack.push((index, child));
        }
    }
    resolve_connections(&mut b, &ids, dict);
    Ok(b.finish(None, fallback_title))
}

fn unwrap_dict(v: &PlistValue) -> Option<&BTreeMap<String, PlistValue>> {
    v.as_dict()
}

fn looks_like_node(dict: &BTreeMap<String, PlistValue>) -> bool {
    TITLE_KEYS.iter().any(|k| dict.contains_key(*k))
        || CHILD_KEYS.iter().any(|k| dict.contains_key(*k))
}

fn title_of(dict: &BTreeMap<String, PlistValue>) -> String {
    for key in TITLE_KEYS {
        match dict.get(key) {
            Some(PlistValue::Str(s)) if !s.trim().is_empty() => return s.trim().to_string(),
            // MindNode 有时把标题包一层 dict：{"title": {"string": "..."}}
            Some(v) => {
                if let Some(inner) = v.as_dict() {
                    for ik in TITLE_KEYS {
                        if let Some(PlistValue::Str(s)) = inner.get(ik)
                            && !s.trim().is_empty()
                        {
                            return s.trim().to_string();
                        }
                    }
                }
            }
            None => {}
        }
    }
    String::new()
}

fn walk_node<'a>(
    b: &mut Builder,
    ids: &mut BTreeMap<String, usize>,
    parent: usize,
    dict: &'a BTreeMap<String, PlistValue>,
    children_out: &mut Vec<&'a BTreeMap<String, PlistValue>>,
) -> Result<usize, ImportError> {
    let title = title_of(dict);
    let index = b.push(parent, title)?;
    for key in ID_KEYS {
        if let Some(v) = dict.get(key) {
            let id_string = v
                .as_str()
                .map(str::to_string)
                .or_else(|| v.as_i64().map(|n| n.to_string()));
            if let Some(s) = id_string {
                ids.insert(s, index);
            }
        }
    }
    // 折叠/链接尽力而为
    if let Some(v) = dict.get("link").or_else(|| dict.get("url"))
        && let Some(s) = v.as_str()
        && crate::is_web_link(s)
        && let Some(n) = b.node_mut(index)
    {
        n.link = Some(s.trim().to_string());
    }
    // 未识别键计数（结构键除外）
    let mut handled: Vec<&str> = TITLE_KEYS.to_vec();
    handled.extend(CHILD_KEYS);
    handled.extend(ID_KEYS);
    handled.extend(["link", "url", "connections", "crossConnections", "style"]);
    for key in dict.keys() {
        if !handled.contains(&key.as_str()) {
            b.skip(format!("mindnode @{key}"));
        }
    }
    for child_key in CHILD_KEYS {
        if let Some(PlistValue::Array(items)) = dict.get(child_key) {
            for item in items {
                if let Some(cd) = item.as_dict() {
                    children_out.push(cd);
                }
            }
        }
    }
    Ok(index)
}

/// 尽力解析交叉连线：connections/crossConnections 里的端点引用。
/// 形态不确定（未经原版确认），兼容几种常见排布：数组项为
/// {startNodeID/endNodeID}、{source/target} 或 [from, to] 二元组。
fn resolve_connections(
    b: &mut Builder,
    ids: &BTreeMap<String, usize>,
    top: &BTreeMap<String, PlistValue>,
) {
    let mut endpoints: Vec<(String, String)> = Vec::new();
    let mut scan = |v: &PlistValue| {
        if let Some(arr) = v.as_array() {
            for item in arr {
                if let Some(d) = item.as_dict() {
                    let pairs = [
                        ("startNodeID", "endNodeID"),
                        ("source", "target"),
                        ("from", "to"),
                        ("startNode", "endNode"),
                    ];
                    for (a, z) in pairs {
                        let pa = d.get(a).and_then(|x| {
                            x.as_str()
                                .map(str::to_string)
                                .or_else(|| x.as_i64().map(|n| n.to_string()))
                        });
                        let pz = d.get(z).and_then(|x| {
                            x.as_str()
                                .map(str::to_string)
                                .or_else(|| x.as_i64().map(|n| n.to_string()))
                        });
                        if let (Some(x), Some(y)) = (pa, pz) {
                            endpoints.push((x, y));
                        }
                    }
                } else if let Some(pair) = item.as_array()
                    && pair.len() == 2
                {
                    let x = pair[0].as_str().map(str::to_string);
                    let y = pair[1].as_str().map(str::to_string);
                    if let (Some(x), Some(y)) = (x, y) {
                        endpoints.push((x, y));
                    }
                }
            }
        }
    };
    for key in ["connections", "crossConnections", "links"] {
        if let Some(v) = top.get(key) {
            scan(v);
        }
    }
    for (x, y) in endpoints {
        match (ids.get(&x), ids.get(&y)) {
            (Some(&a), Some(&z)) => b.relationship(a, z),
            _ => b.skip("connection 未解析端点"),
        }
    }
}
