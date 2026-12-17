//! 引擎解析选区，窗口显示选中项。无窗口时可将 topics 传给接受多选的命令。
use super::{Args, CommandError, Session, id_of, sheet};
use mm_model::TopicKey;
use serde_json::{Value, json};

fn result(s: &Session, page: usize, keys: impl Iterator<Item = TopicKey>) -> Value {
    let topics: Vec<_> = keys.map(|k| id_of(s, k)).collect();
    json!({"sheetIndex":page,"topics":topics})
}
pub(super) fn all(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    Ok(result(s, page, s.doc().walk(s.doc().sheets()[page].root)))
}
