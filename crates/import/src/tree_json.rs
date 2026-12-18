//! 树形 JSON 导图导入（MindMeister `.mind`、Lighten 及通用树形 JSON）。
//!
//! mm-import 不依赖 serde（工作区约束），这里实现一个受限 JSON 解析器：
//! 支持对象/数组/字符串/数字/true/false/null，字符串含标准转义。
//! 语义层宽容试探键名：标题 title/text/name/label，
//! 子主题 children/topics/subtopics/nodes/attached/ideas，
//! 节点标识 id/_id/uid，交叉引用 relationships/connections/links
//! （端点键 end1Id/end2Id、start/end、source/target 或二元组数组）。
//! 未识别键计数进 skipped，绝不静默丢结构。

use crate::{Builder, ImportError, Outline};
use std::collections::BTreeMap;

/// 受限 JSON 值。
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<JsonValue>),
    Obj(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_obj(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Obj(map) => Some(map),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Arr(items) => Some(items),
            _ => None,
        }
    }
}

/// 解析 JSON 文本（输入大小上限由调用方在 decode 层控制）。
pub(crate) fn parse_json(text: &str) -> Result<JsonValue, ImportError> {
    let mut p = Parser {
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.pos != p.bytes.len() {
        return Err(ImportError::Malformed("JSON 末尾有多余内容".into()));
    }
    Ok(v)
}

/// JSON 容器嵌套上限：递归下降每级一层，限制后栈深可控（输入恶意深嵌套时明确报错）。
const MAX_JSON_NESTING: usize = 256;

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn value(&mut self) -> Result<JsonValue, ImportError> {
        self.ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(JsonValue::Str(self.string()?)),
            Some(b't') => self.lit("true", JsonValue::Bool),
            Some(b'f') => self.lit("false", JsonValue::Bool),
            Some(b'n') => self.lit("null", JsonValue::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            _ => Err(ImportError::Malformed(format!(
                "JSON 在第 {} 字节处无法解析",
                self.pos
            ))),
        }
    }

    fn lit(&mut self, word: &str, value: JsonValue) -> Result<JsonValue, ImportError> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(ImportError::Malformed("JSON 字面量错误".into()))
        }
    }

    fn number(&mut self) -> Result<JsonValue, ImportError> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && matches!(
                self.bytes[self.pos],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| ImportError::Malformed("JSON 数字编码错误".into()))?;
        let num: f64 = text
            .parse()
            .map_err(|_| ImportError::Malformed(format!("JSON 数字 {text} 无效")))?;
        Ok(JsonValue::Num(num))
    }

    fn string(&mut self) -> Result<String, ImportError> {
        self.pos += 1; // 跳过开引号
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(ImportError::Malformed("JSON 字符串未闭合".into()));
            };
            self.pos += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(esc) = self.peek() else {
                        return Err(ImportError::Malformed("JSON 转义未闭合".into()));
                    };
                    self.pos += 1;
                    match esc {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'/' => out.push('/'),
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'u' => {
                            let hex = self.bytes.get(self.pos..self.pos + 4).ok_or_else(|| {
                                ImportError::Malformed("JSON \\u 转义截断".into())
                            })?;
                            let hex_str = std::str::from_utf8(hex).map_err(|_| {
                                ImportError::Malformed("JSON \\u 转义编码错误".into())
                            })?;
                            let code = u32::from_str_radix(hex_str, 16)
                                .map_err(|_| ImportError::Malformed("JSON \\u 转义非法".into()))?;
                            self.pos += 4;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(ImportError::Malformed("JSON 未知转义".into())),
                    }
                }
                _ => {
                    // UTF-8 字节原样收集（输入已验证为 UTF-8 文本）
                    let start = self.pos - 1;
                    let mut end = self.pos;
                    while end < self.bytes.len()
                        && self.bytes[end] != b'"'
                        && self.bytes[end] != b'\\'
                        && self.bytes[end] >= 0x20
                    {
                        end += 1;
                    }
                    let chunk = std::str::from_utf8(&self.bytes[start..end])
                        .map_err(|_| ImportError::Malformed("JSON 字符串编码错误".into()))?;
                    out.push_str(chunk);
                    self.pos = end;
                }
            }
        }
    }

    fn object(&mut self) -> Result<JsonValue, ImportError> {
        self.depth += 1;
        if self.depth > MAX_JSON_NESTING {
            return Err(ImportError::Malformed(format!(
                "JSON 容器嵌套超过 {MAX_JSON_NESTING} 层"
            )));
        }
        self.pos += 1;
        let result = self.object_inner();
        self.depth -= 1;
        result
    }

    fn object_inner(&mut self) -> Result<JsonValue, ImportError> {
        let mut map = BTreeMap::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Obj(map));
        }
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return Err(ImportError::Malformed("JSON 对象键必须是字符串".into()));
            }
            let key = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return Err(ImportError::Malformed("JSON 对象缺少冒号".into()));
            }
            self.pos += 1;
            let value = self.value()?;
            map.insert(key, value);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Obj(map));
                }
                _ => return Err(ImportError::Malformed("JSON 对象缺少逗号或闭括号".into())),
            }
        }
    }

    fn array(&mut self) -> Result<JsonValue, ImportError> {
        self.depth += 1;
        if self.depth > MAX_JSON_NESTING {
            return Err(ImportError::Malformed(format!(
                "JSON 容器嵌套超过 {MAX_JSON_NESTING} 层"
            )));
        }
        self.pos += 1;
        let result = self.array_inner();
        self.depth -= 1;
        result
    }

    fn array_inner(&mut self) -> Result<JsonValue, ImportError> {
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Arr(items));
        }
        loop {
            items.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Arr(items));
                }
                _ => return Err(ImportError::Malformed("JSON 数组缺少逗号或闭括号".into())),
            }
        }
    }
}

const TITLE_KEYS: [&str; 4] = ["title", "text", "name", "label"];
const CHILD_KEYS: [&str; 6] = [
    "children",
    "topics",
    "subtopics",
    "nodes",
    "attached",
    "ideas",
];
const ID_KEYS: [&str; 3] = ["id", "_id", "uid"];
const REL_KEYS: [&str; 3] = ["relationships", "connections", "links"];

/// 把树形 JSON 解析成导图。返回主题树与跨主题引用（按 id 引用解析为关系线）。
pub fn parse(bytes: &[u8], fallback_title: &str) -> Result<Outline, ImportError> {
    let text = crate::decode(bytes)?;
    let root = parse_json(text)?;

    // 根节点：对象自身，或剥一层常见包装（root/rootTopic/map/idea）。
    let mut node = &root;
    for wrap in ["root", "rootTopic", "map", "idea", "mindmap"] {
        if let Some(inner) = node.as_obj().and_then(|o| o.get(wrap))
            && inner.as_obj().is_some()
        {
            node = inner;
            break;
        }
    }
    let obj = node
        .as_obj()
        .ok_or_else(|| ImportError::Malformed("JSON 导图根不是对象".into()))?;

    let mut b = Builder::new();
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    // 显式栈遍历（crate 规则：不用递归）；倒序压栈保持文件顺序。
    let mut stack: Vec<(usize, &BTreeMap<String, JsonValue>)> = vec![(0, obj)];
    while let Some((parent, node_obj)) = stack.pop() {
        let mut children: Vec<&BTreeMap<String, JsonValue>> = Vec::new();
        let index = walk(&mut b, &mut ids, parent, node_obj, &mut children)?;
        for child in children.into_iter().rev() {
            stack.push((index, child));
        }
    }
    resolve_relationships(&mut b, &ids, &root);
    Ok(b.finish(None, fallback_title))
}

fn walk<'a>(
    b: &mut Builder,
    ids: &mut BTreeMap<String, usize>,
    parent: usize,
    obj: &'a BTreeMap<String, JsonValue>,
    children_out: &mut Vec<&'a BTreeMap<String, JsonValue>>,
) -> Result<usize, ImportError> {
    let mut title = String::new();
    for key in TITLE_KEYS {
        if let Some(JsonValue::Str(s)) = obj.get(key)
            && !s.trim().is_empty()
        {
            title = s.trim().replace(['\r', '\n'], " ");
            break;
        }
    }
    let index = b.push(parent, title)?;
    for key in ID_KEYS {
        if let Some(v) = obj.get(key) {
            let id_string = match v {
                JsonValue::Str(s) => Some(s.clone()),
                JsonValue::Num(n) => Some(format!("{n}")),
                _ => None,
            };
            if let Some(s) = id_string {
                ids.insert(s, index);
            }
        }
    }
    if let Some(JsonValue::Str(url)) = obj.get("link").or_else(|| obj.get("url"))
        && crate::is_web_link(url)
        && let Some(n) = b.node_mut(index)
    {
        n.link = Some(url.trim().to_string());
    }
    if let Some(JsonValue::Str(note)) = obj.get("note").or_else(|| obj.get("notes"))
        && !note.trim().is_empty()
    {
        b.note_line(index, note.clone());
    }
    // 未识别键计数
    let mut handled: Vec<&str> = TITLE_KEYS.to_vec();
    handled.extend(CHILD_KEYS);
    handled.extend(ID_KEYS);
    handled.extend(REL_KEYS);
    handled.extend([
        "link",
        "url",
        "note",
        "notes",
        "style",
        "root",
        "rootTopic",
        "map",
        "idea",
        "mindmap",
    ]);
    for key in obj.keys() {
        if !handled.contains(&key.as_str()) {
            b.skip(format!("json @{key}"));
        }
    }
    for child_key in CHILD_KEYS {
        if let Some(JsonValue::Arr(items)) = obj.get(child_key) {
            for item in items {
                if let Some(child) = item.as_obj() {
                    children_out.push(child);
                }
            }
        }
    }
    Ok(index)
}

/// 解析顶层（或 root 包装内）的 relationships/connections/links 端点引用。
fn resolve_relationships(b: &mut Builder, ids: &BTreeMap<String, usize>, root: &JsonValue) {
    let mut containers: Vec<&BTreeMap<String, JsonValue>> = Vec::new();
    if let Some(o) = root.as_obj() {
        containers.push(o);
        for wrap in ["root", "rootTopic", "map", "idea", "mindmap"] {
            if let Some(inner) = o.get(wrap).and_then(JsonValue::as_obj) {
                containers.push(inner);
            }
        }
    }
    let mut endpoints: Vec<(String, String)> = Vec::new();
    for container in containers {
        for key in REL_KEYS {
            if let Some(arr) = container.get(key).and_then(JsonValue::as_arr) {
                for item in arr {
                    if let Some(d) = item.as_obj() {
                        let pairs = [
                            ("end1Id", "end2Id"),
                            ("start", "end"),
                            ("source", "target"),
                            ("from", "to"),
                            ("startId", "endId"),
                        ];
                        for (a, z) in pairs {
                            let pa = json_id(d.get(a));
                            let pz = json_id(d.get(z));
                            if let (Some(x), Some(y)) = (pa, pz) {
                                endpoints.push((x, y));
                            }
                        }
                    } else if let Some(pair) = item.as_arr()
                        && pair.len() == 2
                    {
                        let x = json_id(pair.first());
                        let y = json_id(pair.get(1));
                        if let (Some(x), Some(y)) = (x, y) {
                            endpoints.push((x, y));
                        }
                    }
                }
            }
        }
    }
    for (x, y) in endpoints {
        match (ids.get(&x), ids.get(&y)) {
            (Some(&a), Some(&z)) => b.relationship(a, z),
            _ => b.skip("relationship 未解析端点"),
        }
    }
}

fn json_id(v: Option<&JsonValue>) -> Option<String> {
    match v? {
        JsonValue::Str(s) => Some(s.clone()),
        JsonValue::Num(n) => Some(format!("{n}")),
        _ => None,
    }
}
