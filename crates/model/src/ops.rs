use crate::{Document, ModelError, Sheet, Slot, TopicKey};

/// 原子操作。每个操作成功后都返回能把文档恢复原状的逆操作。
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    SetTitle {
        topic: TopicKey,
        title: Option<String>,
    },
    SetFolded {
        topic: TopicKey,
        folded: bool,
    },
    /// 把一棵不在文档里的子树接到 `parent` 的第 `index` 个位置。
    Attach {
        topic: TopicKey,
        parent: TopicKey,
        index: usize,
    },
    /// 把子树从文档里摘下来。主题本身保留，撤销时原样接回。
    Detach {
        topic: TopicKey,
    },
    /// 移动子树。`index` 是把它从原位置取走之后、在新父主题下的位置。
    Move {
        topic: TopicKey,
        parent: TopicKey,
        index: usize,
    },
    SetSheetTitle {
        sheet: usize,
        title: Option<String>,
    },
    InsertSheet {
        index: usize,
        sheet: Box<Sheet>,
    },
    RemoveSheet {
        index: usize,
    },
}

impl Document {
    /// 应用一个操作并返回逆操作。失败时文档不变。
    pub fn apply(&mut self, op: Op) -> Result<Op, ModelError> {
        let inverse = match op {
            Op::SetTitle { topic, title } => {
                self.require_live(topic)?;
                let old = std::mem::replace(&mut self.topic_mut(topic)?.title, title);
                Op::SetTitle { topic, title: old }
            }
            Op::SetFolded { topic, folded } => {
                self.require_live(topic)?;
                let old = std::mem::replace(&mut self.topic_mut(topic)?.folded, folded);
                Op::SetFolded { topic, folded: old }
            }
            Op::Attach {
                topic,
                parent,
                index,
            } => self.attach(topic, parent, index)?,
            Op::Detach { topic } => self.detach(topic)?,
            Op::Move {
                topic,
                parent,
                index,
            } => self.move_topic(topic, parent, index)?,
            Op::SetSheetTitle { sheet, title } => {
                let entry = self.sheets.get_mut(sheet).ok_or(ModelError::NoSuchSheet)?;
                let old = std::mem::replace(&mut entry.title, title);
                Op::SetSheetTitle { sheet, title: old }
            }
            Op::InsertSheet { index, sheet } => self.insert_sheet(index, *sheet)?,
            Op::RemoveSheet { index } => self.remove_sheet(index)?,
        };
        self.revision += 1;
        Ok(inverse)
    }

    fn require_unlocked(&self, parent: TopicKey) -> Result<(), ModelError> {
        let topic = self.get(parent)?;
        if topic.order_locked {
            Err(ModelError::OrderLocked(topic.id.clone()))
        } else {
            Ok(())
        }
    }

    fn require_unpinned(&self, root: TopicKey) -> Result<(), ModelError> {
        match self
            .walk(root)
            .filter_map(|k| self.topic(k))
            .find(|t| t.pinned)
        {
            Some(topic) => Err(ModelError::Pinned(topic.id.clone())),
            None => Ok(()),
        }
    }

    fn attach(
        &mut self,
        topic: TopicKey,
        parent: TopicKey,
        index: usize,
    ) -> Result<Op, ModelError> {
        self.require_live(parent)?;
        if self.get(topic)?.parent.is_some() || self.is_live(topic) {
            return Err(ModelError::AlreadyAttached);
        }
        self.require_unlocked(parent)?;
        let len = self.get(parent)?.children.len();
        if index > len {
            return Err(ModelError::IndexOutOfRange { index, len });
        }
        self.index_subtree(topic)?;
        self.topic_mut(parent)?.children.insert(index, topic);
        let node = self.topic_mut(topic)?;
        node.parent = Some(parent);
        node.slot = Slot::Attached;
        Ok(Op::Detach { topic })
    }

    fn detach(&mut self, topic: TopicKey) -> Result<Op, ModelError> {
        let node = self.require_live(topic)?;
        let parent = node.parent.ok_or(ModelError::IsRoot)?;
        if node.slot != Slot::Attached {
            return Err(ModelError::NotAttached);
        }
        self.require_unlocked(parent)?;
        self.require_unpinned(topic)?;
        let index = self.child_index(parent, topic)?;
        self.topic_mut(parent)?.children.remove(index);
        self.topic_mut(topic)?.parent = None;
        self.unindex_subtree(topic);
        Ok(Op::Attach {
            topic,
            parent,
            index,
        })
    }

    fn move_topic(
        &mut self,
        topic: TopicKey,
        new_parent: TopicKey,
        index: usize,
    ) -> Result<Op, ModelError> {
        let node = self.require_live(topic)?;
        let old_parent = node.parent.ok_or(ModelError::IsRoot)?;
        if node.slot != Slot::Attached {
            return Err(ModelError::NotAttached);
        }
        self.require_live(new_parent)?;
        let mut cursor = Some(new_parent);
        while let Some(key) = cursor {
            if key == topic {
                return Err(ModelError::WouldCycle);
            }
            cursor = self.get(key)?.parent;
        }
        self.require_unlocked(old_parent)?;
        self.require_unlocked(new_parent)?;
        let old_index = self.child_index(old_parent, topic)?;
        let len = self.get(new_parent)?.children.len() - usize::from(old_parent == new_parent);
        if index > len {
            return Err(ModelError::IndexOutOfRange { index, len });
        }
        self.topic_mut(old_parent)?.children.remove(old_index);
        self.topic_mut(new_parent)?.children.insert(index, topic);
        self.topic_mut(topic)?.parent = Some(new_parent);
        Ok(Op::Move {
            topic,
            parent: old_parent,
            index: old_index,
        })
    }

    fn insert_sheet(&mut self, index: usize, sheet: Sheet) -> Result<Op, ModelError> {
        let len = self.sheets.len();
        if index > len {
            return Err(ModelError::IndexOutOfRange { index, len });
        }
        if sheet.id.is_empty() || self.sheets.iter().any(|s| s.id == sheet.id) {
            return Err(ModelError::DuplicateId(sheet.id));
        }
        if self.get(sheet.root)?.parent.is_some() || self.is_live(sheet.root) {
            return Err(ModelError::AlreadyAttached);
        }
        self.index_subtree(sheet.root)?;
        self.sheets.insert(index, sheet);
        Ok(Op::RemoveSheet { index })
    }

    fn remove_sheet(&mut self, index: usize) -> Result<Op, ModelError> {
        if self.sheets.len() <= 1 {
            return Err(ModelError::LastSheet);
        }
        let root = self.sheets.get(index).ok_or(ModelError::NoSuchSheet)?.root;
        self.require_unpinned(root)?;
        let sheet = self.sheets.remove(index);
        self.unindex_subtree(root);
        Ok(Op::InsertSheet {
            index,
            sheet: Box::new(sheet),
        })
    }

    fn child_index(&self, parent: TopicKey, child: TopicKey) -> Result<usize, ModelError> {
        self.get(parent)?
            .children
            .iter()
            .position(|&k| k == child)
            .ok_or(ModelError::Corrupt("父主题的子项里找不到该主题"))
    }
}
