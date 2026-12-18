//! 导入：把外部的文本和大纲格式解析成一棵与文件格式无关的主题树 [`Outline`]。
//!
//! 这一层只管解析，不碰文档。会话层拿到 [`Outline`] 后用原子操作把它建成
//! 一张新画布，所以导入可以撤销。
//!
//! 外部文件都当作不可信输入：输入大小、嵌套深度、主题数量都有上限，超过就
//! 明确报错；遍历一律用显式栈，不用递归。
//!
//! 各格式里本软件不会转换的内容（样式、图标、关系线等）不猜，只在
//! [`Outline::skipped`] 里按名称计数，交给调用方如实告诉用户。

mod freemind;
mod markdown;
mod mindmanager;
mod mindnode;
mod opml;
mod plist_xml;
mod tree_json;
mod xml;

pub use freemind::parse as freemind;
pub use markdown::parse as markdown;
pub use mindmanager::parse as mindmanager;
pub use mindnode::parse as mindnode;
pub use opml::parse as opml;
pub use tree_json::parse as tree_json;

use std::collections::BTreeMap;
use std::fmt;

/// 输入文件的大小上限（字节）。
pub const MAX_INPUT_BYTES: usize = 16 << 20;
/// 主题嵌套深度上限，中心主题为第 0 层。
pub const MAX_DEPTH: usize = 1_000;
/// 一次导入最多生成的主题数。
pub const MAX_TOPICS: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    TooLarge {
        limit: usize,
    },
    TooDeep {
        limit: usize,
    },
    TooManyTopics {
        limit: usize,
    },
    /// 输入不是 UTF-8 文本。
    NotUtf8,
    /// XML 语法错误。
    Xml(String),
    /// 语法正确，但不是这种格式应有的结构。
    Malformed(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { limit } => write!(f, "文件超过 {limit} 字节的导入上限"),
            Self::TooDeep { limit } => write!(f, "主题嵌套超过 {limit} 层的导入上限"),
            Self::TooManyTopics { limit } => write!(f, "主题数超过 {limit} 个的导入上限"),
            Self::NotUtf8 => write!(f, "文件不是 UTF-8 编码的文本，目前只支持 UTF-8"),
            Self::Xml(e) => write!(f, "XML 解析失败：{e}"),
            Self::Malformed(e) => write!(f, "文件结构不对：{e}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// 树上的一个主题。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Node {
    pub title: String,
    /// 纯文本备注。
    pub note: Option<String>,
    pub folded: bool,
    /// 网页链接（http、https、mailto）。
    pub link: Option<String>,
    /// 父主题在 [`Outline::nodes`] 里的序号；中心主题为 `None`。
    pub parent: Option<usize>,
    /// 中心主题为 0。
    pub depth: usize,
}

/// 解析结果。`nodes[0]` 是中心主题，其余按先序排列：父主题总在子主题之前，
/// 同一父主题下的子主题按文件里的顺序出现。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    /// 文件里自带的标题（例如 OPML 的 `head/title`），可用作画布名。
    pub title: Option<String>,
    pub nodes: Vec<Node>,
    /// 跨主题关系线：`(起点序号, 终点序号)`，序号是 `nodes` 里的位置。
    /// 来源：FreeMind arrowlink、MindManager Relationship、树形 JSON 的 id 引用。
    pub relationships: Vec<(usize, usize)>,
    /// 没有转换的内容，键是元素名、`@属性名` 或说明文字，值是出现次数。
    pub skipped: BTreeMap<String, usize>,
}

impl Outline {
    /// 子主题序号，按顺序。
    pub fn children(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes
            .iter()
            .enumerate()
            .filter(move |(_, n)| n.parent == Some(index))
            .map(|(i, _)| i)
    }
}

/// 逐个追加主题，同时检查深度和数量上限。
///
/// 一开始就有一个虚拟的中心主题（序号 0）。文件里只有一个顶层主题、且虚拟
/// 中心主题上没有备注时，[`Builder::finish`] 让那个顶层主题成为中心主题；
/// 否则虚拟中心主题用调用方给的标题。
pub(crate) struct Builder {
    nodes: Vec<Node>,
    notes: Vec<Vec<String>>,
    skipped: BTreeMap<String, usize>,
    relationships: Vec<(usize, usize)>,
}

impl Builder {
    pub fn new() -> Self {
        Self {
            nodes: vec![Node::default()],
            notes: vec![Vec::new()],
            skipped: BTreeMap::new(),
            relationships: Vec::new(),
        }
    }

    pub fn push(&mut self, parent: usize, title: String) -> Result<usize, ImportError> {
        let depth = self
            .nodes
            .get(parent)
            .map(|p| p.depth + 1)
            .ok_or_else(|| ImportError::Malformed("父主题不存在".into()))?;
        if depth > MAX_DEPTH {
            return Err(ImportError::TooDeep { limit: MAX_DEPTH });
        }
        // 虚拟中心主题不计数。
        if self.nodes.len() > MAX_TOPICS {
            return Err(ImportError::TooManyTopics { limit: MAX_TOPICS });
        }
        self.nodes.push(Node {
            title,
            parent: Some(parent),
            depth,
            ..Node::default()
        });
        self.notes.push(Vec::new());
        Ok(self.nodes.len() - 1)
    }

    pub fn node_mut(&mut self, index: usize) -> Option<&mut Node> {
        self.nodes.get_mut(index)
    }

    /// 给主题的备注追加一行。
    pub fn note_line(&mut self, index: usize, line: String) {
        if let Some(lines) = self.notes.get_mut(index) {
            lines.push(line);
        }
    }

    pub fn skip(&mut self, what: impl Into<String>) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }

    /// 登记一条跨主题关系线：去重、跳过自环与越界引用。
    pub fn relationship(&mut self, end1: usize, end2: usize) {
        if end1 == end2
            || end1 >= self.nodes.len()
            || end2 >= self.nodes.len()
            || self.relationships.contains(&(end1, end2))
        {
            return;
        }
        self.relationships.push((end1, end2));
    }

    pub fn finish(mut self, title: Option<String>, fallback: &str) -> Outline {
        for (node, lines) in self.nodes.iter_mut().zip(self.notes) {
            let start = lines.iter().position(|l| !l.trim().is_empty());
            let end = lines.iter().rposition(|l| !l.trim().is_empty());
            if let (Some(start), Some(end)) = (start, end) {
                let text = lines[start..=end].join("\n");
                node.note = Some(match node.note.take() {
                    Some(existing) => format!("{existing}\n{text}"),
                    None => text,
                });
            }
        }
        let top_level = self.nodes.iter().filter(|n| n.parent == Some(0)).count();
        let virtual_root_empty = self.nodes.first().is_some_and(|r| r.note.is_none());
        if top_level == 1 && virtual_root_empty {
            self.nodes.remove(0);
            for node in &mut self.nodes {
                node.parent = node.parent.and_then(|p| p.checked_sub(1));
                node.depth = node.depth.saturating_sub(1);
            }
            if let Some(root) = self.nodes.first_mut() {
                root.parent = None;
            }
            // 主题序号整体减一，关系线端点同步重映射；指向虚拟根的引用丢弃。
            self.relationships = self
                .relationships
                .iter()
                .filter_map(|(a, b)| {
                    let x = a.checked_sub(1)?;
                    let y = b.checked_sub(1)?;
                    (x != y).then_some((x, y))
                })
                .collect();
        } else if let Some(root) = self.nodes.first_mut() {
            root.title = title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| fallback.to_string());
        }
        Outline {
            title,
            nodes: self.nodes,
            relationships: self.relationships,
            skipped: self.skipped,
        }
    }
}

/// 检查大小并按 UTF-8 解码，去掉开头的 BOM。
pub(crate) fn decode(bytes: &[u8]) -> Result<&str, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge {
            limit: MAX_INPUT_BYTES,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text))
}

/// 本软件当作网页链接接受的链接。其他形式（本地文件、文件内跳转）不转换。
pub(crate) fn is_web_link(link: &str) -> bool {
    let lower = link.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}
