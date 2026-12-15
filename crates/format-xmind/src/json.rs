use crate::FormatError;
use serde::Deserialize;
use serde_json::Value;

/// JSON 嵌套层数上限。一层主题占三层 JSON，对应大约 2,700 层主题。
pub const MAX_JSON_DEPTH: usize = 8_192;

/// 超过这个层数就换到大栈线程里解析。serde_json 默认的递归上限是 128。
const INLINE_DEPTH: usize = 100;
const DEEP_PARSE_STACK: usize = 256 * 1024 * 1024;

/// 不解析，只数括号，得到最大嵌套层数。
pub(crate) fn nesting_depth(bytes: &[u8]) -> usize {
    let (mut depth, mut max) = (0usize, 0usize);
    let (mut in_string, mut escaped) = (false, false);
    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                max = max.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Value, FormatError> {
    let depth = nesting_depth(bytes);
    if depth > MAX_JSON_DEPTH {
        return Err(FormatError::TooDeep {
            depth,
            max: MAX_JSON_DEPTH,
        });
    }
    if depth <= INLINE_DEPTH {
        return Ok(serde_json::from_slice(bytes)?);
    }
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("deep-json".into())
            .stack_size(DEEP_PARSE_STACK)
            .spawn_scoped(scope, || -> Result<Value, serde_json::Error> {
                let mut de = serde_json::Deserializer::from_slice(bytes);
                de.disable_recursion_limit();
                let value = Value::deserialize(&mut de)?;
                de.end()?;
                Ok(value)
            })?;
        match worker.join() {
            Ok(result) => Ok(result?),
            Err(_) => Err(FormatError::Json("解析线程异常退出".into())),
        }
    })
}
