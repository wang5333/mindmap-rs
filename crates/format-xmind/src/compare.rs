use crate::package::CONTENT_JSON;
use crate::{FormatError, json};
use serde_json::Value;
use std::io::{Cursor, Read};
use std::rc::Rc;
use zip::ZipArchive;

enum Path {
    Root,
    Key(Rc<Path>, String),
    Index(Rc<Path>, usize),
}

impl Path {
    fn render(&self) -> String {
        let mut parts = Vec::new();
        let mut cur = self;
        loop {
            match cur {
                Path::Root => break,
                Path::Key(parent, key) => {
                    parts.push(format!(".{key}"));
                    cur = parent;
                }
                Path::Index(parent, index) => {
                    parts.push(format!("[{index}]"));
                    cur = parent;
                }
            }
        }
        parts.reverse();
        format!("${}", parts.concat())
    }
}

/// 比较两份 `content.json` 的内容，返回不同之处（最多 `limit` 条）。
///
/// 键的顺序和空白不算差异。唯一放行的规范化是：空的子主题列表与没有子主题视为相同。
pub fn semantic_diff(a: &[u8], b: &[u8], limit: usize) -> Result<Vec<String>, FormatError> {
    let mut a = json::parse(a)?;
    let mut b = json::parse(b)?;
    normalize(&mut a);
    normalize(&mut b);

    let mut found = Vec::new();
    let mut stack = vec![(&a, &b, Rc::new(Path::Root))];
    while let Some((left, right, path)) = stack.pop() {
        if found.len() >= limit {
            break;
        }
        match (left, right) {
            (Value::Object(l), Value::Object(r)) => {
                for (key, lv) in l {
                    let child = Rc::new(Path::Key(path.clone(), key.clone()));
                    match r.get(key) {
                        Some(rv) => stack.push((lv, rv, child)),
                        None => found.push(format!("{} 丢失", child.render())),
                    }
                }
                for key in r.keys().filter(|k| !l.contains_key(*k)) {
                    found.push(format!(
                        "{} 多出",
                        Path::Key(path.clone(), key.clone()).render()
                    ));
                }
            }
            (Value::Array(l), Value::Array(r)) => {
                if l.len() != r.len() {
                    found.push(format!(
                        "{} 的数量从 {} 变为 {}",
                        path.render(),
                        l.len(),
                        r.len()
                    ));
                    continue;
                }
                for (i, (lv, rv)) in l.iter().zip(r).enumerate() {
                    stack.push((lv, rv, Rc::new(Path::Index(path.clone(), i))));
                }
            }
            (l, r) if l == r => {}
            (l, r) => found.push(format!(
                "{} 从 {} 变为 {}",
                path.render(),
                brief(l),
                brief(r)
            )),
        }
    }
    found.truncate(limit);
    Ok(found)
}

/// 比较两个文件包：条目名称和顺序、`content.json` 的内容、其余条目的字节。
pub fn package_diff(a: &[u8], b: &[u8], limit: usize) -> Result<Vec<String>, FormatError> {
    let mut left = ZipArchive::new(Cursor::new(a))?;
    let mut right = ZipArchive::new(Cursor::new(b))?;
    let names = |archive: &ZipArchive<Cursor<&[u8]>>| -> Vec<String> {
        (0..archive.len())
            .filter_map(|i| archive.name_for_index(i).map(str::to_string))
            .collect()
    };
    let (left_names, right_names) = (names(&left), names(&right));
    if left_names != right_names {
        return Ok(vec![format!(
            "条目列表不同：{left_names:?} 变为 {right_names:?}"
        )]);
    }

    let mut found = Vec::new();
    for name in &left_names {
        let (mut lb, mut rb) = (Vec::new(), Vec::new());
        left.by_name(name)?.read_to_end(&mut lb)?;
        right.by_name(name)?.read_to_end(&mut rb)?;
        if name == CONTENT_JSON {
            found.extend(semantic_diff(&lb, &rb, limit)?);
        } else if lb != rb {
            found.push(format!("条目 {name} 的内容变了"));
        }
        if found.len() >= limit {
            break;
        }
    }
    found.truncate(limit);
    Ok(found)
}

fn normalize(root: &mut Value) {
    let mut stack = vec![root];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items.iter_mut()),
            Value::Object(map) => {
                let emptied = match map.get_mut("children") {
                    Some(Value::Object(groups)) => {
                        groups.retain(|_, g| !matches!(g, Value::Array(items) if items.is_empty()));
                        groups.is_empty()
                    }
                    _ => false,
                };
                if emptied {
                    map.shift_remove("children");
                }
                stack.extend(map.values_mut());
            }
            _ => {}
        }
    }
}

fn brief(value: &Value) -> String {
    match value {
        Value::Object(_) => "对象".into(),
        Value::Array(_) => "列表".into(),
        other => {
            let text = other.to_string();
            match text.char_indices().nth(40) {
                Some((cut, _)) => format!("{}…", &text[..cut]),
                None => text,
            }
        }
    }
}
