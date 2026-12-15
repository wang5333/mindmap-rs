use mm_model::Extra;
use serde_json::Value;

/// 新建文档的默认结构名称。取自公开资料，尚未用原版样本确认。
pub const DEFAULT_STRUCTURE: &str = "org.xmind.ui.map.unbalanced";

/// 新画布需要带上的格式字段。
pub fn sheet_extra() -> Extra {
    class("sheet")
}

/// 新画布的中心主题需要带上的格式字段。
pub fn root_topic_extra() -> Extra {
    class("topic")
}

fn class(name: &str) -> Extra {
    let mut extra = Extra::new();
    extra.insert("class".into(), Value::String(name.into()));
    extra
}
