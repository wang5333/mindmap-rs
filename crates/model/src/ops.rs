use crate::{AuxGroup, Document, Extra, ModelError, Sheet, Slot, TopicKey};
use serde_json::Value;

/// 主题上由专门的操作负责的字段。概要和外框按子主题的序号划范围，
/// 随意改动会让结构保护失效，所以也不能当普通字段改。
const TOPIC_RESERVED: [&str; 7] = [
    "id",
    "title",
    "children",
    "structureClass",
    "branch",
    "summaries",
    "boundaries",
];
/// 画布上由专门的操作负责的字段。关系线引用主题 ID，要和删除保护一起处理。
const SHEET_RESERVED: [&str; 4] = ["id", "title", "rootTopic", "relationships"];

/// 原子操作。每个操作成功后都返回能把文档恢复原状的逆操作。
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    SetRelationshipPoints {
        sheet: usize,
        id: String,
        value: Option<Value>,
        position: Option<usize>,
    },
    SetSummaryRange {
        topic: TopicKey,
        start: usize,
        end: usize,
    },
    /// 改某个概要对象（`summaries[index]`）的非结构字段（如 `style`），语义同 [`Op::SetBoundaryField`]。
    SetSummaryField {
        topic: TopicKey,
        index: usize,
        key: String,
        value: Option<Value>,
        position: Option<usize>,
    },
    /// 换掉主题的 `boundaries` 数组：`value` 为 `None` 时删掉这个字段。外框的范围用
    /// 子主题下标表示，调用方负责校验；连列表一起换，撤销才能原样放回去。
    SetBoundaryList {
        topic: TopicKey,
        value: Option<Value>,
    },
    /// 改某个外框对象（`boundaries[index]`）的一个字段，语义同 [`Op::SetTopicField`]。
    SetBoundaryField {
        topic: TopicKey,
        index: usize,
        key: String,
        value: Option<Value>,
        position: Option<usize>,
    },
    /// 设置或清除主题的子项顺序锁。外框、概要加入后要锁住父主题的子主题顺序。
    SetOrderLocked {
        topic: TopicKey,
        locked: bool,
    },
    /// 换掉画布的 `relationships` 数组：`value` 为 `None` 时删掉这个字段。
    SetRelationshipList {
        sheet: usize,
        value: Option<Value>,
    },
    /// 设置或清除主题的「被引用」标志。被关系线等引用的主题不能删。
    SetPinned {
        topic: TopicKey,
        pinned: bool,
    },
    SetRelationshipText {
        sheet: usize,
        id: String,
        placeholder: bool,
        value: Option<Value>,
        position: Option<usize>,
    },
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
    /// 自由主题在画布根的附属组内独立排序，撤销时保留两级下标。
    AttachFloating {
        topic: TopicKey,
        parent: TopicKey,
        group: usize,
        index: usize,
    },
    DetachFloating {
        topic: TopicKey,
    },
    /// 在附属子项的第 group 个位置插入独立的标注组，不改变普通子主题的顺序。
    AttachCallout {
        topic: TopicKey,
        parent: TopicKey,
        group: usize,
    },
    /// 撤销标注插入，连同子树一起摘下。
    DetachCallout {
        topic: TopicKey,
    },
    /// 给 `parent` 插入一个概要主题：把 `topic` 挂到 children.summary 组末尾，
    /// 并在 `summary` 的 `summaries` 里加一条 `{id: entry_id, range: "(start,end)", topicId}`。
    /// 同时把父主题的 `order_locked` 置为 true：概要范围按子主题下标计算，子主题一移动就错位。
    AttachSummary {
        topic: TopicKey,
        parent: TopicKey,
        entry_id: String,
        start: usize,
        end: usize,
    },
    /// 撤销新增的概要：从 children.summary 和 `summaries` 里移除 `topic` 的条目，
    /// 并把 `order_locked` 恢复到插入前的值。字段记下插入时的全部位置，撤销要逐字还原。
    DetachSummary {
        topic: TopicKey,
        parent: TopicKey,
        group: usize,
        index: usize,
        entry_index: usize,
        entry: Value,
        start: usize,
        end: usize,
        group_created: bool,
        summaries_was_absent: bool,
        order_locked_before: bool,
    },
    /// 移动子树。`index` 是把它从原位置取走之后、在新父主题下的位置。
    Move {
        topic: TopicKey,
        parent: TopicKey,
        index: usize,
    },
    /// 改主题的结构。`None` 表示跟随上级。
    SetStructure {
        topic: TopicKey,
        structure: Option<String>,
    },
    /// 设置或删除主题上的一个普通字段（标记、标签、备注、链接、样式等）。
    /// `value` 为 `None` 表示删除。`position` 只在撤销删除时使用，把字段放回原来的位置，
    /// 这样写回文件时字段顺序不变。
    SetTopicField {
        topic: TopicKey,
        key: String,
        value: Option<Value>,
        position: Option<usize>,
    },
    /// 设置或删除画布上的一个普通字段。含义同 [`Op::SetTopicField`]。
    SetSheetField {
        sheet: usize,
        key: String,
        value: Option<Value>,
        position: Option<usize>,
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

struct DetachSummaryParts {
    topic: TopicKey,
    parent: TopicKey,
    group: usize,
    index: usize,
    entry_index: usize,
    entry: Value,
    start: usize,
    end: usize,
    group_created: bool,
    summaries_was_absent: bool,
    order_locked_before: bool,
}

impl Document {
    fn relationship_mut(&mut self, sheet: usize, id: &str) -> Result<&mut Extra, ModelError> {
        let arr = self
            .sheets
            .get_mut(sheet)
            .ok_or(ModelError::NoSuchSheet)?
            .extra
            .get_mut("relationships")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| ModelError::ReservedField("relationships".into()))?;
        let mut matches = arr
            .iter_mut()
            .filter(|v| v.get("id").and_then(Value::as_str) == Some(id));
        let map = matches
            .next()
            .ok_or_else(|| ModelError::ReservedField(id.to_owned()))?
            .as_object_mut()
            .ok_or_else(|| ModelError::ReservedField(id.to_owned()))?;
        if id.is_empty() || matches.next().is_some() {
            return Err(ModelError::ReservedField(id.to_owned()));
        }
        Ok(map)
    }
    pub fn summary_range(
        &self,
        topic: TopicKey,
    ) -> Result<(TopicKey, usize, usize, usize), ModelError> {
        let t = self.require_live(topic)?;
        match t.slot() {
            crate::Slot::Aux(k) if k == "summary" => {}
            _ => return Err(ModelError::ReservedField("summaries".into())),
        }
        let parent = match t.parent() {
            Some(p) => p,
            None => return Err(ModelError::ReservedField("summaries".into())),
        };
        let p = self.require_live(parent)?;
        if !p.order_locked {
            return Err(ModelError::ReservedField("summaries".into()));
        }
        let arr = p
            .extra
            .get("summaries")
            .and_then(Value::as_array)
            .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
        let mut matches = arr
            .iter()
            .enumerate()
            .filter(|(_, v)| v.get("topicId").and_then(Value::as_str) == Some(t.id.as_str()));
        let (idx, obj) = matches
            .next()
            .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
        let range_str = obj
            .get("range")
            .and_then(Value::as_str)
            .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
        let (start, end) = range_str
            .split_once(',')
            .and_then(|(s, e)| {
                let s = s.trim_start_matches('(').trim();
                let e = e.trim_end_matches(')').trim();
                Some((s.parse::<usize>().ok()?, e.parse::<usize>().ok()?))
            })
            .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
        let len = p.children().len();
        if matches.next().is_some()
            || range_str != format!("({start},{end})")
            || start > end
            || end >= len
        {
            return Err(ModelError::ReservedField("summaries".into()));
        }
        Ok((parent, idx, start, end))
    }
}
impl Document {
    /// 应用一个操作并返回逆操作。失败时文档不变。
    pub fn apply(&mut self, op: Op) -> Result<Op, ModelError> {
        let inverse = match op {
            Op::SetRelationshipPoints {
                sheet,
                id,
                value,
                position,
            } => {
                let map = self.relationship_mut(sheet, &id)?;

                // 校验新旧 controlPoints：只允许缺失或非空对象
                for old in map.get("controlPoints").into_iter().chain(value.as_ref()) {
                    let obj = old
                        .as_object()
                        .ok_or(ModelError::ReservedField("controlPoints".into()))?;
                    if obj.is_empty() {
                        return Err(ModelError::ReservedField("controlPoints".into()));
                    }
                    for (k, v) in obj {
                        if k != "0" && k != "1" {
                            return Err(ModelError::ReservedField("controlPoints".into()));
                        }
                        let pt = v
                            .as_object()
                            .ok_or(ModelError::ReservedField("controlPoints".into()))?;
                        if pt.len() != 2
                            || !pt.contains_key("x")
                            || !pt.contains_key("y")
                            || !pt["x"].is_number()
                            || !pt["y"].is_number()
                        {
                            return Err(ModelError::ReservedField("controlPoints".into()));
                        }
                    }
                }

                // 委托 set_field 完成实际写入并返回 (旧值, 位置) 用于逆操作
                let (old_value, pos) = set_field(map, "controlPoints", value, position);

                // 尾表达式：构造逆 Op
                Op::SetRelationshipPoints {
                    sheet,
                    id,
                    value: old_value,
                    position: pos,
                }
            }
            Op::SetSummaryRange { topic, start, end } => {
                let (parent, idx, old_s, old_e) = self.summary_range(topic)?;
                let p = self.require_live(parent)?;
                let len = p.children().len();
                if start > end || end >= len {
                    return Err(ModelError::ReservedField("summaries".into()));
                }
                let arr = self
                    .topic_mut(parent)?
                    .extra
                    .get_mut("summaries")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
                let obj = arr
                    .get_mut(idx)
                    .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
                let new_range = format!("({},{})", start, end);
                obj.as_object_mut()
                    .ok_or_else(|| ModelError::ReservedField("summaries".into()))?
                    .insert("range".into(), Value::String(new_range));
                Op::SetSummaryRange {
                    topic,
                    start: old_s,
                    end: old_e,
                }
            }
            Op::SetSummaryField {
                topic,
                index,
                key,
                value,
                position,
            } => {
                self.require_live(topic)?;
                if matches!(key.as_str(), "id" | "range" | "topicId") {
                    return Err(ModelError::ReservedField("summaries".into()));
                }
                let obj = self
                    .topic_mut(topic)?
                    .extra
                    .get_mut("summaries")
                    .and_then(Value::as_array_mut)
                    .and_then(|items| items.get_mut(index))
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| ModelError::ReservedField("summaries".into()))?;
                let (value, position) = set_field(obj, &key, value, position);
                Op::SetSummaryField {
                    topic,
                    index,
                    key,
                    value,
                    position,
                }
            }
            Op::SetBoundaryList { topic, value } => {
                self.require_live(topic)?;
                if value.as_ref().is_some_and(|v| !v.is_array()) {
                    return Err(ModelError::ReservedField("boundaries".into()));
                }
                let old = self
                    .topic(topic)
                    .and_then(|t| t.extra.get("boundaries"))
                    .cloned();
                match &value {
                    Some(value) => {
                        self.topic_mut(topic)?
                            .extra
                            .insert("boundaries".into(), value.clone());
                    }
                    None => {
                        self.topic_mut(topic)?.extra.shift_remove("boundaries");
                    }
                }
                Op::SetBoundaryList { topic, value: old }
            }
            Op::SetBoundaryField {
                topic,
                index,
                key,
                value,
                position,
            } => {
                self.require_live(topic)?;
                if key == "id" {
                    return Err(ModelError::ReservedField("boundaries".into()));
                }
                let obj = self
                    .topic_mut(topic)?
                    .extra
                    .get_mut("boundaries")
                    .and_then(Value::as_array_mut)
                    .and_then(|items| items.get_mut(index))
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| ModelError::ReservedField("boundaries".into()))?;
                let (value, position) = set_field(obj, &key, value, position);
                Op::SetBoundaryField {
                    topic,
                    index,
                    key,
                    value,
                    position,
                }
            }
            Op::SetOrderLocked { topic, locked } => {
                self.require_live(topic)?;
                let old = std::mem::replace(&mut self.topic_mut(topic)?.order_locked, locked);
                Op::SetOrderLocked { topic, locked: old }
            }
            Op::SetRelationshipList { sheet, value } => {
                if value.as_ref().is_some_and(|v| !v.is_array()) {
                    return Err(ModelError::ReservedField("relationships".into()));
                }
                let entry = self.sheets.get_mut(sheet).ok_or(ModelError::NoSuchSheet)?;
                let old = entry.extra.get("relationships").cloned();
                match &value {
                    Some(value) => {
                        entry.extra.insert("relationships".into(), value.clone());
                    }
                    None => {
                        entry.extra.shift_remove("relationships");
                    }
                }
                Op::SetRelationshipList { sheet, value: old }
            }
            Op::SetPinned { topic, pinned } => {
                self.require_live(topic)?;
                let old = std::mem::replace(&mut self.topic_mut(topic)?.pinned, pinned);
                Op::SetPinned { topic, pinned: old }
            }
            Op::SetRelationshipText {
                sheet,
                id,
                placeholder,
                value,
                position,
            } => {
                let map = self.relationship_mut(sheet, &id)?;
                if map.contains_key("attributedTitle")
                    || map.get("title").is_some_and(|v| !v.is_string())
                    || map.get("titleUnedited").is_some_and(|v| !v.is_boolean())
                {
                    return Err(ModelError::ReservedField(id));
                }
                if let Some(ref v) = value {
                    let ok = if placeholder {
                        v.is_boolean()
                    } else {
                        v.is_string()
                    };
                    if !ok {
                        return Err(ModelError::ReservedField(id.clone()));
                    }
                }
                let (value, position) = set_field(
                    map,
                    if placeholder {
                        "titleUnedited"
                    } else {
                        "title"
                    },
                    value,
                    position,
                );
                Op::SetRelationshipText {
                    sheet,
                    id,
                    placeholder,
                    value,
                    position,
                }
            }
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
            Op::AttachFloating {
                topic,
                parent,
                group,
                index,
            } => self.attach_floating(topic, parent, group, index)?,
            Op::DetachFloating { topic } => self.detach_floating(topic)?,
            Op::AttachCallout {
                topic,
                parent,
                group,
            } => self.attach_callout(topic, parent, group)?,
            Op::DetachCallout { topic } => self.detach_callout(topic)?,
            Op::AttachSummary {
                topic,
                parent,
                entry_id,
                start,
                end,
            } => self.attach_summary(topic, parent, entry_id, start, end)?,
            Op::DetachSummary {
                topic,
                parent,
                group,
                index,
                entry_index,
                entry,
                start,
                end,
                group_created,
                summaries_was_absent,
                order_locked_before,
            } => self.detach_summary(DetachSummaryParts {
                topic,
                parent,
                group,
                index,
                entry_index,
                entry,
                start,
                end,
                group_created,
                summaries_was_absent,
                order_locked_before,
            })?,
            Op::Move {
                topic,
                parent,
                index,
            } => self.move_topic(topic, parent, index)?,
            Op::SetStructure { topic, structure } => {
                self.require_live(topic)?;
                let old = std::mem::replace(&mut self.topic_mut(topic)?.structure, structure);
                Op::SetStructure {
                    topic,
                    structure: old,
                }
            }
            Op::SetTopicField {
                topic,
                key,
                value,
                position,
            } => {
                self.require_live(topic)?;
                if TOPIC_RESERVED.contains(&key.as_str()) {
                    return Err(ModelError::ReservedField(key));
                }
                let (value, position) =
                    set_field(&mut self.topic_mut(topic)?.extra, &key, value, position);
                Op::SetTopicField {
                    topic,
                    key,
                    value,
                    position,
                }
            }
            Op::SetSheetField {
                sheet,
                key,
                value,
                position,
            } => {
                if SHEET_RESERVED.contains(&key.as_str()) {
                    return Err(ModelError::ReservedField(key));
                }
                let entry = self.sheets.get_mut(sheet).ok_or(ModelError::NoSuchSheet)?;
                let (value, position) = set_field(&mut entry.extra, &key, value, position);
                Op::SetSheetField {
                    sheet,
                    key,
                    value,
                    position,
                }
            }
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

    /// 原版只读第一个标注（docs/format/02 §2.1）。保留已有组，拒绝覆盖或追加。
    /// 允许命令在为多选分配新主题之前先检查所有目标。
    pub fn callout_insert_index(&self, parent: TopicKey) -> Result<usize, ModelError> {
        let node = self.require_live(parent)?;
        self.require_unlocked(parent)?;
        if node.aux.iter().any(|g| g.kind == "callout") {
            return Err(ModelError::CalloutExists(node.id.clone()));
        }
        Ok(node.aux.len())
    }

    fn attach_callout(
        &mut self,
        topic: TopicKey,
        parent: TopicKey,
        group: usize,
    ) -> Result<Op, ModelError> {
        let len = self.callout_insert_index(parent)?;
        if group > len {
            return Err(ModelError::IndexOutOfRange { index: group, len });
        }
        if self.get(topic)?.parent.is_some() || self.is_live(topic) {
            return Err(ModelError::AlreadyAttached);
        }
        self.index_subtree(topic)?;
        self.topic_mut(parent)?.aux.insert(
            group,
            AuxGroup {
                kind: "callout".into(),
                items: vec![topic],
            },
        );
        let node = self.topic_mut(topic)?;
        node.parent = Some(parent);
        node.slot = Slot::Aux("callout".into());
        Ok(Op::DetachCallout { topic })
    }

    fn detach_callout(&mut self, topic: TopicKey) -> Result<Op, ModelError> {
        let parent = self.require_live(topic)?.parent.ok_or(ModelError::IsRoot)?;
        self.require_unlocked(parent)?;
        self.require_unpinned(topic)?;
        let group = self
            .get(parent)?
            .aux
            .iter()
            .position(|g| g.kind == "callout" && g.items == [topic])
            .ok_or(ModelError::NotAttached)?;
        self.topic_mut(parent)?.aux.remove(group);
        self.topic_mut(topic)?.parent = None;
        self.unindex_subtree(topic);
        Ok(Op::AttachCallout {
            topic,
            parent,
            group,
        })
    }

    fn attach_summary(
        &mut self,
        topic: TopicKey,
        parent: TopicKey,
        entry_id: String,
        start: usize,
        end: usize,
    ) -> Result<Op, ModelError> {
        let p = self.require_live(parent)?;
        if self.get(topic)?.parent.is_some() || self.is_live(topic) {
            return Err(ModelError::AlreadyAttached);
        }
        if start > end || end >= p.children.len() {
            return Err(ModelError::ReservedField("summaries".into()));
        }
        let summaries: Vec<Value> = match p.extra.get("summaries") {
            None => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            Some(_) => return Err(ModelError::ReservedField("summaries".into())),
        };
        if entry_id.is_empty()
            || summaries
                .iter()
                .any(|v| v.get("id").and_then(Value::as_str) == Some(entry_id.as_str()))
        {
            return Err(ModelError::ReservedField("summaries".into()));
        }
        let existing = p.aux.iter().position(|g| g.kind == "summary");
        let (group, index) = match existing {
            Some(group) => (group, p.aux[group].items.len()),
            None => (p.aux.len(), 0),
        };
        let group_created = existing.is_none();
        let summaries_was_absent = p.extra.get("summaries").is_none();
        let order_locked_before = p.order_locked;
        let entry = serde_json::json!({
            "id": entry_id,
            "range": format!("({start},{end})"),
            "topicId": self.get(topic)?.id,
        });
        self.index_subtree(topic)?;
        if group_created {
            self.topic_mut(parent)?.aux.push(crate::AuxGroup {
                kind: "summary".into(),
                items: vec![topic],
            });
        } else {
            self.topic_mut(parent)?.aux[group].items.push(topic);
        }
        let node = self.topic_mut(topic)?;
        node.parent = Some(parent);
        node.slot = Slot::Aux("summary".into());
        let p_mut = self.topic_mut(parent)?;
        p_mut.order_locked = true;
        match p_mut.extra.get_mut("summaries") {
            Some(Value::Array(items)) => items.push(entry.clone()),
            _ => {
                p_mut
                    .extra
                    .insert("summaries".into(), Value::Array(vec![entry.clone()]));
            }
        }
        Ok(Op::DetachSummary {
            topic,
            parent,
            group,
            index,
            entry_index: summaries.len(),
            entry,
            start,
            end,
            group_created,
            summaries_was_absent,
            order_locked_before,
        })
    }

    fn detach_summary(&mut self, parts: DetachSummaryParts) -> Result<Op, ModelError> {
        let DetachSummaryParts {
            topic,
            parent,
            group,
            index,
            entry_index,
            entry,
            start,
            end,
            group_created,
            summaries_was_absent,
            order_locked_before,
        } = parts;
        self.require_live(parent)?;
        let ok_item = self
            .get(parent)?
            .aux
            .get(group)
            .is_some_and(|g| g.kind == "summary" && g.items.get(index) == Some(&topic));
        if !ok_item {
            return Err(ModelError::NotAttached);
        }
        let ok_entry = self
            .get(parent)?
            .extra
            .get("summaries")
            .and_then(Value::as_array)
            .is_some_and(|items| items.get(entry_index) == Some(&entry));
        if !ok_entry {
            return Err(ModelError::ReservedField("summaries".into()));
        }
        let id = entry
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| ModelError::ReservedField("summaries".into()))?
            .to_string();
        let p_mut = self.topic_mut(parent)?;
        p_mut.aux[group].items.remove(index);
        if group_created || p_mut.aux[group].items.is_empty() {
            p_mut.aux.remove(group);
        }
        if let Some(Value::Array(items)) = p_mut.extra.get_mut("summaries")
            && entry_index < items.len()
        {
            items.remove(entry_index);
            if items.is_empty() && summaries_was_absent {
                p_mut.extra.remove("summaries");
            }
        }
        p_mut.order_locked = order_locked_before;
        self.topic_mut(topic)?.parent = None;
        self.unindex_subtree(topic);
        Ok(Op::AttachSummary {
            topic,
            parent,
            entry_id: id,
            start,
            end,
        })
    }

    fn attach_floating(
        &mut self,
        topic: TopicKey,
        parent: TopicKey,
        group: usize,
        index: usize,
    ) -> Result<Op, ModelError> {
        if self.require_live(parent)?.parent.is_some() {
            return Err(ModelError::NoSuchSheet);
        }
        self.require_unlocked(parent)?;

        let t = self.get(topic)?;
        if t.parent.is_some() || self.is_live(topic) {
            return Err(ModelError::AlreadyAttached);
        }

        let aux = self.get(parent)?.aux();

        let existing = aux.iter().position(|g| g.kind == "detached");

        let len = if let Some(gi) = existing {
            if group != gi {
                return Err(ModelError::NotAttached);
            }
            aux[gi].items.len()
        } else {
            if group > aux.len() {
                return Err(ModelError::IndexOutOfRange {
                    index: group,
                    len: aux.len(),
                });
            }
            0
        };
        if index > len {
            return Err(ModelError::IndexOutOfRange { index, len });
        }

        self.index_subtree(topic)?;
        let aux = &mut self.topic_mut(parent)?.aux;
        if existing.is_some() {
            aux[group].items.insert(index, topic);
        } else {
            aux.insert(
                group,
                AuxGroup {
                    kind: "detached".into(),
                    items: vec![topic],
                },
            );
        }
        let node = self.topic_mut(topic)?;
        node.parent = Some(parent);
        node.slot = Slot::Aux("detached".into());
        Ok(Op::DetachFloating { topic })
    }

    fn detach_floating(&mut self, topic: TopicKey) -> Result<Op, ModelError> {
        let parent = self.require_live(topic)?.parent.ok_or(ModelError::IsRoot)?;
        if self.get(parent)?.parent.is_some() {
            return Err(ModelError::NotAttached);
        }
        self.require_unpinned(topic)?;
        self.require_unlocked(parent)?;

        let aux = self.get(parent)?.aux();
        let (group, index) = aux
            .iter()
            .enumerate()
            .filter(|(_, g)| g.kind == "detached")
            .find_map(|(gi, g)| g.items.iter().position(|&t| t == topic).map(|ii| (gi, ii)))
            .ok_or(ModelError::NotAttached)?;

        let aux = &mut self.topic_mut(parent)?.aux;
        aux[group].items.remove(index);
        if aux[group].items.is_empty() {
            aux.remove(group);
        }
        self.topic_mut(topic)?.parent = None;
        self.unindex_subtree(topic);

        Ok(Op::AttachFloating {
            topic,
            parent,
            group,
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

/// 设置或删除一个字段，返回撤销时要用的旧值和位置。
/// 已有的字段原地替换；新字段放在 `position`，没有指定就放在最后。
fn set_field(
    extra: &mut Extra,
    key: &str,
    value: Option<Value>,
    position: Option<usize>,
) -> (Option<Value>, Option<usize>) {
    match value {
        Some(value) => {
            if let Some(slot) = extra.get_mut(key) {
                return (Some(std::mem::replace(slot, value)), None);
            }
            match position {
                Some(index) if index <= extra.len() => {
                    extra.shift_insert(index, key.to_string(), value);
                }
                _ => {
                    extra.insert(key.to_string(), value);
                }
            }
            (None, None)
        }
        None => {
            let index = extra.keys().position(|k| k == key);
            (extra.shift_remove(key), index)
        }
    }
}
