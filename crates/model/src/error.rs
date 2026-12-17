use std::fmt;

/// 模型拒绝一次操作的原因。被拒绝的操作不会留下半次修改。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    NoSuchTopic,
    /// 主题已经不在文档里（例如已被删除）。
    NotLive,
    IsRoot,
    WouldCycle,
    IndexOutOfRange {
        index: usize,
        len: usize,
    },
    /// 父主题下有依赖子项顺序、但本软件还不会维护的数据（如概要、外框的范围）。
    OrderLocked(String),
    /// 主题被本软件还不会维护的数据引用（如关系线端点、主题链接）。
    Pinned(String),
    /// 只有普通子主题支持移动和删除，概要、标注、自由主题暂不支持。
    NotAttached,
    AlreadyAttached,
    CalloutExists(String),
    DuplicateId(String),
    NoSuchSheet,
    LastSheet,
    TooManyTopics,
    /// 这个字段有专门的操作负责，不能当作普通字段直接改。
    ReservedField(String),
    /// 只允许在文档构建阶段调用的方法被用在了已生效的主题上。
    BuilderOnly,
    /// 内部结构不一致，属于程序缺陷。
    Corrupt(&'static str),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchTopic => write!(f, "主题不存在"),
            Self::NotLive => write!(f, "主题已不在文档中"),
            Self::IsRoot => write!(f, "中心主题不能移动或删除"),
            Self::WouldCycle => write!(f, "不能把主题移到它自己或它的子主题下面"),
            Self::IndexOutOfRange { index, len } => {
                write!(f, "插入位置 {index} 超出范围（最多 {len}）")
            }
            Self::OrderLocked(id) => write!(
                f,
                "主题 {id} 下有概要或外框，调整它的子主题顺序会破坏它们的范围，暂不支持"
            ),
            Self::Pinned(id) => {
                write!(
                    f,
                    "主题 {id} 是关系线或链接的目标，删除会留下断链，暂不支持"
                )
            }
            Self::NotAttached => write!(f, "概要、标注和自由主题暂不支持移动或删除"),
            Self::AlreadyAttached => write!(f, "主题已经在文档中"),
            Self::CalloutExists(id) => write!(f, "主题 {id} 已有标注，不能重复插入"),
            Self::DuplicateId(id) => write!(f, "ID 重复或为空：{id:?}"),
            Self::NoSuchSheet => write!(f, "画布不存在"),
            Self::LastSheet => write!(f, "文档至少要保留一张画布"),
            Self::TooManyTopics => write!(f, "主题数量超出上限"),
            Self::ReservedField(key) => write!(f, "字段 {key} 有专门的操作负责，不能直接修改"),
            Self::BuilderOnly => write!(f, "该方法只能在构建文档时使用"),
            Self::Corrupt(what) => write!(f, "文档内部结构不一致：{what}"),
        }
    }
}

impl std::error::Error for ModelError {}
