use mm_model::ModelError;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// 不是 ZIP 包，或者包已经损坏到无法列出条目。
    NotZip(String),
    Zip(String),
    Json(String),
    TooDeep {
        depth: usize,
        max: usize,
    },
    TooLarge {
        name: String,
        limit: u64,
    },
    TooManyEntries(usize),
    /// 文件只读，原因见内容。只读文件只能原样另存。
    ReadOnly(String),
    Model(ModelError),
    Crypto(String),
    Io(String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotZip(e) => write!(f, "不是有效的 .xmind 文件：{e}"),
            Self::Zip(e) => write!(f, "文件包读写失败：{e}"),
            Self::Json(e) => write!(f, "JSON 解析失败：{e}"),
            Self::TooDeep { depth, max } => {
                write!(f, "内容嵌套 {depth} 层，超过上限 {max} 层")
            }
            Self::TooLarge { name, limit } => write!(f, "{name} 解压后超过 {limit} 字节"),
            Self::TooManyEntries(n) => write!(f, "文件包里有 {n} 个条目，超过上限"),
            Self::ReadOnly(reason) => write!(f, "文件只读：{reason}"),
            Self::Model(e) => write!(f, "{e}"),
            Self::Crypto(e) => write!(f, "加解密失败：{e}"),
            Self::Io(e) => write!(f, "读写失败：{e}"),
        }
    }
}

impl std::error::Error for FormatError {}

impl From<zip::result::ZipError> for FormatError {
    fn from(e: zip::result::ZipError) -> Self {
        Self::Zip(e.to_string())
    }
}

impl From<serde_json::Error> for FormatError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e.to_string())
    }
}

impl From<std::io::Error> for FormatError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<ModelError> for FormatError {
    fn from(e: ModelError) -> Self {
        Self::Model(e)
    }
}
