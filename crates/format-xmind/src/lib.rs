//! `.xmind` 文件包的读写。
//!
//! 三条原则：
//! 1. 没有改动的文件原样写回，一个字节都不变。
//! 2. 改动之后只重写 `content.json`，其余条目按原始压缩数据复制；
//!    `content.json` 里不认识的字段保留在模型的 `extra` 里写回。
//! 3. 看不懂的文件只读打开，只允许原样另存，不猜测、不修复。
//!
//! 这里对格式的认识来自公开资料和合成样本，尚未用原版生成的文件逐项核对。
//! 核对结果记录在 `corpus/` 的样本清单里。

mod compare;
mod crypto;
mod error;
mod json;
mod package;
mod read;
mod template;
mod write;

pub use compare::{package_diff, semantic_diff};
pub use crypto::{hmac_sha256_hex, sha256_hex};
pub use error::FormatError;
pub use json::MAX_JSON_DEPTH;
pub use package::{
    Access, Diagnostic, EntryInfo, Generation, Opened, Package, SalvagedZip, open,
    open_with_password, salvage_zip_entries,
};
pub use template::{DEFAULT_STRUCTURE, root_topic_extra, sheet_extra};
