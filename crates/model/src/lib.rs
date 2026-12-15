//! 文档模型：画布、主题树和可逆的原子操作。
//!
//! 这一层不知道磁盘、窗口和时钟，也不解释任何文件格式的私有字段。
//! 不认识的数据原样放在 `extra` 里，由格式层读出和写回。
//!
//! 文档只能通过 [`Document::apply`] 修改。每个 [`Op`] 成功后返回它的逆操作，
//! 撤销、重做、Agent 编辑和将来的协作都建立在这一组操作上。

mod check;
mod error;
mod ops;

pub use error::ModelError;
pub use ops::Op;

use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// 模型不解释的附加数据，键的顺序保持读入时的顺序。
pub type Extra = Map<String, Value>;

/// 主题在文档内的编号。主题被删除后编号不复用，撤销可以把它原样接回去。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TopicKey(u32);

impl TopicKey {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// 主题挂在父主题的哪一组子项里。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Slot {
    /// 普通子主题。
    #[default]
    Attached,
    /// 其他类别（自由主题、概要、标注等），名称取自文件。
    Aux(String),
}

/// 一组非普通子主题。
#[derive(Clone, Debug, PartialEq)]
pub struct AuxGroup {
    pub kind: String,
    pub items: Vec<TopicKey>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Topic {
    /// 对外 ID，移动、撤销、保存后保持不变。
    pub id: String,
    /// 文件里没有标题时为 `None`，写回时也不补标题。
    pub title: Option<String>,
    pub folded: bool,
    /// 这棵子树使用的结构名称，由布局层解释。
    pub structure: Option<String>,
    pub extra: Extra,
    /// 子项顺序被 `extra` 里的数据依赖，结构性修改会被拒绝。由格式层设置。
    pub order_locked: bool,
    /// 被本软件还不会维护的数据引用，删除会被拒绝。由格式层设置。
    pub pinned: bool,
    parent: Option<TopicKey>,
    slot: Slot,
    children: Vec<TopicKey>,
    aux: Vec<AuxGroup>,
}

impl Topic {
    pub fn new(id: impl Into<String>, title: Option<String>) -> Self {
        Self {
            id: id.into(),
            title,
            ..Self::default()
        }
    }

    pub fn title_str(&self) -> &str {
        self.title.as_deref().unwrap_or("")
    }

    pub fn parent(&self) -> Option<TopicKey> {
        self.parent
    }

    pub fn slot(&self) -> &Slot {
        &self.slot
    }

    /// 普通子主题，按显示顺序。
    pub fn children(&self) -> &[TopicKey] {
        &self.children
    }

    pub fn aux(&self) -> &[AuxGroup] {
        &self.aux
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub id: String,
    pub title: Option<String>,
    pub root: TopicKey,
    pub extra: Extra,
}

#[derive(Clone, Debug, Default)]
pub struct Document {
    topics: Vec<Topic>,
    sheets: Vec<Sheet>,
    /// 只收录仍在文档里的主题。
    live: HashMap<String, TopicKey>,
    /// 所有分配过的 ID，包括已删除但还能撤销回来的主题。
    known_ids: HashSet<String>,
    revision: u64,
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    /// 每成功应用一次操作加一。后台任务用它判断结果是否过期。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    pub fn topic(&self, key: TopicKey) -> Option<&Topic> {
        self.topics.get(key.index())
    }

    /// 按对外 ID 查找仍在文档里的主题。
    pub fn find(&self, id: &str) -> Option<TopicKey> {
        self.live.get(id).copied()
    }

    pub fn is_live(&self, key: TopicKey) -> bool {
        self.topic(key)
            .is_some_and(|t| self.live.get(&t.id) == Some(&key))
    }

    pub fn live_count(&self) -> usize {
        self.live.len()
    }

    /// 这个 ID 是否已被占用，包括已删除的主题和画布。生成新 ID 时用来避让。
    pub fn knows_id(&self, id: &str) -> bool {
        self.known_ids.contains(id) || self.sheets.iter().any(|s| s.id == id)
    }

    /// 从 `root` 开始按先序遍历，先普通子主题，再其他类别。
    pub fn walk(&self, root: TopicKey) -> Walk<'_> {
        Walk {
            doc: self,
            stack: vec![root],
        }
    }

    /// 主题所在画布的序号。
    pub fn sheet_of(&self, key: TopicKey) -> Option<usize> {
        let mut cur = key;
        while let Some(parent) = self.topic(cur)?.parent {
            cur = parent;
        }
        self.sheets.iter().position(|s| s.root == cur)
    }

    pub fn depth(&self, key: TopicKey) -> usize {
        let mut depth = 0;
        let mut cur = key;
        while let Some(parent) = self.topic(cur).and_then(|t| t.parent) {
            depth += 1;
            cur = parent;
        }
        depth
    }

    /// 两份文档的内容是否相同。只比较会写进文件的数据，不比较内部编号。
    pub fn content_eq(&self, other: &Document) -> bool {
        if self.sheets.len() != other.sheets.len() {
            return false;
        }
        let mut stack = Vec::new();
        for (a, b) in self.sheets.iter().zip(&other.sheets) {
            if a.id != b.id || a.title != b.title || a.extra != b.extra {
                return false;
            }
            stack.push((a.root, b.root));
        }
        while let Some((ka, kb)) = stack.pop() {
            let (Some(a), Some(b)) = (self.topic(ka), other.topic(kb)) else {
                return false;
            };
            if a.id != b.id
                || a.title != b.title
                || a.folded != b.folded
                || a.structure != b.structure
                || a.extra != b.extra
                || a.children.len() != b.children.len()
            {
                return false;
            }
            stack.extend(a.children.iter().copied().zip(b.children.iter().copied()));
            let mut groups_b = b.aux.iter().filter(|g| !g.items.is_empty());
            for ga in a.aux.iter().filter(|g| !g.items.is_empty()) {
                match groups_b.next() {
                    Some(gb) if ga.kind == gb.kind && ga.items.len() == gb.items.len() => {
                        stack.extend(ga.items.iter().copied().zip(gb.items.iter().copied()));
                    }
                    _ => return false,
                }
            }
            if groups_b.next().is_some() {
                return false;
            }
        }
        true
    }

    // ---- 构建文档（格式层读文件、会话层新建主题时使用）----

    /// 分配一个还没接入文档的主题，不检查 ID 是否重复。读取文件时使用。
    pub fn alloc(&mut self, topic: Topic) -> Result<TopicKey, ModelError> {
        let key = u32::try_from(self.topics.len())
            .map(TopicKey)
            .map_err(|_| ModelError::TooManyTopics)?;
        self.known_ids.insert(topic.id.clone());
        self.topics.push(Topic {
            parent: None,
            slot: Slot::Attached,
            children: Vec::new(),
            aux: Vec::new(),
            ..topic
        });
        Ok(key)
    }

    /// 分配一个新主题，ID 为空或已被占用时拒绝。之后用 [`Op::Attach`] 接入文档。
    pub fn create(&mut self, topic: Topic) -> Result<TopicKey, ModelError> {
        if topic.id.is_empty() || self.knows_id(&topic.id) {
            return Err(ModelError::DuplicateId(topic.id));
        }
        self.alloc(topic)
    }

    /// 把 `child` 接到 `parent` 的末尾。两者都必须还没接入文档。
    pub fn link(
        &mut self,
        parent: TopicKey,
        slot: Slot,
        child: TopicKey,
    ) -> Result<(), ModelError> {
        if self.is_live(parent) || self.is_live(child) {
            return Err(ModelError::BuilderOnly);
        }
        if self.topic(parent).is_none() {
            return Err(ModelError::NoSuchTopic);
        }
        let node = self.topic_mut(child)?;
        if node.parent.is_some() {
            return Err(ModelError::AlreadyAttached);
        }
        node.parent = Some(parent);
        node.slot = slot.clone();
        let parent = self.topic_mut(parent)?;
        match slot {
            Slot::Attached => parent.children.push(child),
            Slot::Aux(kind) => match parent.aux.iter_mut().find(|g| g.kind == kind) {
                Some(group) => group.items.push(child),
                None => parent.aux.push(AuxGroup {
                    kind,
                    items: vec![child],
                }),
            },
        }
        Ok(())
    }

    /// 把一棵构建好的树作为新画布加入文档。
    ///
    /// 返回有问题的 ID（重复，或为空时记作空字符串）。这些主题仍能显示，
    /// 但无法按 ID 定位，调用方应把文档当作只读。
    pub fn push_sheet(&mut self, sheet: Sheet) -> Result<Vec<String>, ModelError> {
        let root = self.topic(sheet.root).ok_or(ModelError::NoSuchTopic)?;
        if root.parent.is_some() || self.is_live(sheet.root) {
            return Err(ModelError::AlreadyAttached);
        }
        let mut problems = Vec::new();
        let keys: Vec<TopicKey> = self.walk(sheet.root).collect();
        for key in keys {
            let id = self.topic(key).map(|t| t.id.clone()).unwrap_or_default();
            if id.is_empty() || self.live.contains_key(&id) {
                problems.push(id);
            } else {
                self.live.insert(id, key);
            }
        }
        self.sheets.push(sheet);
        Ok(problems)
    }

    /// 标记主题被外部数据引用。由格式层在读完文件后调用。
    pub fn mark_pinned(&mut self, key: TopicKey) -> Result<(), ModelError> {
        self.topic_mut(key)?.pinned = true;
        Ok(())
    }

    // ---- 内部工具 ----

    fn topic_mut(&mut self, key: TopicKey) -> Result<&mut Topic, ModelError> {
        self.topics
            .get_mut(key.index())
            .ok_or(ModelError::NoSuchTopic)
    }

    fn get(&self, key: TopicKey) -> Result<&Topic, ModelError> {
        self.topic(key).ok_or(ModelError::NoSuchTopic)
    }

    fn require_live(&self, key: TopicKey) -> Result<&Topic, ModelError> {
        let topic = self.get(key)?;
        if self.live.get(&topic.id) == Some(&key) {
            Ok(topic)
        } else {
            Err(ModelError::NotLive)
        }
    }

    /// 把一棵还没接入的子树登记到索引里。有任何 ID 冲突就整体拒绝。
    fn index_subtree(&mut self, root: TopicKey) -> Result<(), ModelError> {
        let keys: Vec<TopicKey> = self.walk(root).collect();
        let mut seen = HashSet::new();
        for &key in &keys {
            let id = &self.get(key)?.id;
            if id.is_empty() || self.live.contains_key(id) || !seen.insert(id.as_str()) {
                return Err(ModelError::DuplicateId(id.clone()));
            }
        }
        for key in keys {
            let id = self.get(key)?.id.clone();
            self.live.insert(id, key);
        }
        Ok(())
    }

    fn unindex_subtree(&mut self, root: TopicKey) {
        let keys: Vec<TopicKey> = self.walk(root).collect();
        for key in keys {
            if let Some(topic) = self.topics.get(key.index())
                && self.live.get(&topic.id) == Some(&key)
            {
                self.live.remove(&topic.id);
            }
        }
    }
}

/// 先序遍历，使用显式栈，深树不会耗尽调用栈。
pub struct Walk<'a> {
    doc: &'a Document,
    stack: Vec<TopicKey>,
}

impl Iterator for Walk<'_> {
    type Item = TopicKey;

    fn next(&mut self) -> Option<TopicKey> {
        let key = self.stack.pop()?;
        if let Some(topic) = self.doc.topic(key) {
            for group in topic.aux.iter().rev() {
                self.stack.extend(group.items.iter().rev());
            }
            self.stack.extend(topic.children.iter().rev());
        }
        Some(key)
    }
}
