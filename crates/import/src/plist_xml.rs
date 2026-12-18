//! Apple plist XML（`plist`/`dict`/`array`/`key`/`string`/…）的只读解析。
//!
//! MindNode `.mindnode`、iThoughts `.itmz` 等格式的主体是 plist 编码的对象树。
//! 这里只实现解析为通用值树，不理解任何具体格式的语义；格式层自行解释键名。
//! 二进制 plist 不支持——遇到时格式层必须明确报错而不是乱猜。

use crate::ImportError;
use crate::xml::{document, name};
use std::collections::BTreeMap;

/// plist 值树。
#[derive(Clone, Debug, PartialEq)]
pub enum PlistValue {
    Str(String),
    Bool(bool),
    Int(i64),
    Real(f64),
    Data(Vec<u8>),
    Array(Vec<PlistValue>),
    Dict(BTreeMap<String, PlistValue>),
}

impl PlistValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[PlistValue]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_dict(&self) -> Option<&BTreeMap<String, PlistValue>> {
        match self {
            Self::Dict(map) => Some(map),
            _ => None,
        }
    }

    /// 宽松取整：整数直取，字符串尝试解析。
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
}

/// 解析 plist XML 文本为值树。要求根元素为 `<plist>`，内含恰好一个值元素。
pub(crate) fn parse(text: &str) -> Result<PlistValue, ImportError> {
    let doc = document(text)?;
    let root = doc.root_element();
    if name(&root) != "plist" {
        return Err(ImportError::Malformed(format!(
            "根元素是 <{}>，不是 <plist>",
            name(&root)
        )));
    }
    let mut values = root.children().filter(|n| n.is_element());
    let Some(first) = values.next() else {
        return Err(ImportError::Malformed("<plist> 里没有值元素".into()));
    };
    parse_element(&first)
}

fn element_text(node: &roxmltree::Node<'_, '_>) -> String {
    node.text().unwrap_or_default().trim().to_string()
}

fn parse_element(node: &roxmltree::Node<'_, '_>) -> Result<PlistValue, ImportError> {
    match name(node) {
        "string" => Ok(PlistValue::Str(element_text(node))),
        "true" => Ok(PlistValue::Bool(true)),
        "false" => Ok(PlistValue::Bool(false)),
        "integer" => Ok(PlistValue::Int(element_text(node).parse().unwrap_or(0))),
        "real" => Ok(PlistValue::Real(element_text(node).parse().unwrap_or(0.0))),
        "data" => {
            // base64 简单解码；非法字符跳过（plist 数据通常规整）。
            let cleaned: String = element_text(node)
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            Ok(PlistValue::Data(base64_decode(&cleaned)))
        }
        "date" => Ok(PlistValue::Str(element_text(node))),
        "array" => {
            let mut items = Vec::new();
            for child in node.children().filter(|n| n.is_element()) {
                items.push(parse_element(&child)?);
            }
            Ok(PlistValue::Array(items))
        }
        "dict" => {
            let mut map = BTreeMap::new();
            let mut pending_key: Option<String> = None;
            for child in node.children().filter(|n| n.is_element()) {
                if name(&child) == "key" {
                    pending_key = Some(element_text(&child));
                } else if let Some(k) = pending_key.take() {
                    map.insert(k, parse_element(&child)?);
                }
            }
            Ok(PlistValue::Dict(map))
        }
        other => Err(ImportError::Malformed(format!(
            "plist 中出现未知元素 <{other}>"
        ))),
    }
}

fn base64_decode(input: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        let Some(v) = val(byte) else { continue };
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}
