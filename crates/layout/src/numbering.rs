//! 编号文本的生成。算法来自 docs/format/05 §12（依据原版核心，未经样本核对）。
//!
//! - 对父主题的 attached 子主题按文档顺序，按 pattern 分开计数；
//!   带 fixedIndex 的主题把计数器重置到 fixedIndex 再取用（重新编号）。
//! - tiered 时把父主题的编号文本原样拼在前面（逐级拼接，不再加分隔符，
//!   与文档「文本前面再拼上父主题的编号文本」一致；分隔符是否另有规则未确认）。
//! - 罗马数字上限 3999，超出按阿拉伯数字回退（文档标注超出时表现未查）。
//! - 编号是否跨不同 pattern 的兄弟重置：文档标注拿不准，这里按同 pattern 计数实现。

use mm_model::Document;

/// 读取主题的编号扩展（org.xmind.ui.numbering，content 是直接的对象）。
fn numbering_ext(doc: &Document, topic: mm_model::TopicKey) -> Option<&mm_model::Extra> {
    let extensions = doc.topic(topic)?.extra.get("extensions")?.as_array()?;
    for ext in extensions {
        if ext.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.numbering") {
            return ext.get("content").and_then(|c| c.as_object());
        }
    }
    None
}

/// 主题自己的编号设置：pattern、tiered、fixedIndex。
pub(crate) struct NumberingSpec {
    pub pattern: String,
    pub tiered: bool,
    pub fixed_index: Option<u64>,
}

pub(crate) fn spec_of(doc: &Document, topic: mm_model::TopicKey) -> Option<NumberingSpec> {
    let content = numbering_ext(doc, topic)?;
    let pattern = content.get("pattern")?.as_str()?.to_string();
    let tiered = matches!(content.get("tiered"), Some(v) if v.as_bool() == Some(true));
    let fixed_index = content.get("fixedIndex").and_then(|v| v.as_u64());
    Some(NumberingSpec {
        pattern,
        tiered,
        fixed_index,
    })
}

/// 1-based 序号格式化为带 "." 后缀的编号文本（序号 0 显示为 1）。
pub(crate) fn format(pattern: &str, index: u64) -> String {
    let n = index + 1;
    match pattern {
        "numeral-roman" => format!("{}.", roman(n)),
        "alphabet-uppercase" => format!("{}.", alpha(n, true)),
        "alphabet-lowercase" => format!("{}.", alpha(n, false)),
        _ => format!("{n}."),
    }
}

fn roman(n: u64) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    let mut out = String::new();
    let mut rest = n;
    for (value, symbol) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while rest >= value {
            out.push_str(symbol);
            rest -= value;
        }
    }
    out
}

/// 表格列名式字母序号：1→A、26→Z、27→AA。
fn alpha(n: u64, upper: bool) -> String {
    let base = if upper { b'A' } else { b'a' };
    let mut digits = Vec::new();
    let mut rest = n;
    while rest > 0 {
        rest -= 1;
        digits.push((base + (rest % 26) as u8) as char);
        rest /= 26;
    }
    digits.iter().rev().collect()
}
