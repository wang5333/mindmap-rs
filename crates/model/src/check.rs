use crate::{Document, Slot, TopicKey};
use std::collections::HashSet;

impl Document {
    /// 检查内部结构是否自洽。测试在每次随机操作后调用。
    pub fn check(&self) -> Result<(), String> {
        let mut seen: HashSet<TopicKey> = HashSet::new();
        let mut indexed = 0usize;
        for sheet in &self.sheets {
            let root = self
                .topic(sheet.root)
                .ok_or_else(|| format!("画布 {} 的中心主题不存在", sheet.id))?;
            if root.parent.is_some() {
                return Err(format!("画布 {} 的中心主题有父主题", sheet.id));
            }
            for key in self.walk(sheet.root) {
                let topic = self
                    .topic(key)
                    .ok_or_else(|| format!("编号 {} 指向不存在的主题", key.index()))?;
                if !seen.insert(key) {
                    return Err(format!("主题 {} 在树里出现了两次", topic.id));
                }
                if self.live.get(&topic.id) == Some(&key) {
                    indexed += 1;
                }
                for &child in &topic.children {
                    self.check_child(key, child, &Slot::Attached)?;
                }
                for group in &topic.aux {
                    let slot = Slot::Aux(group.kind.clone());
                    for &child in &group.items {
                        self.check_child(key, child, &slot)?;
                    }
                }
            }
        }
        if indexed != self.live.len() {
            return Err(format!(
                "索引里有 {} 个主题，树里能找到 {} 个",
                self.live.len(),
                indexed
            ));
        }
        Ok(())
    }

    fn check_child(&self, parent: TopicKey, child: TopicKey, slot: &Slot) -> Result<(), String> {
        let topic = self
            .topic(child)
            .ok_or_else(|| format!("子项编号 {} 指向不存在的主题", child.index()))?;
        if topic.parent != Some(parent) {
            return Err(format!("主题 {} 记录的父主题和实际位置不一致", topic.id));
        }
        if &topic.slot != slot {
            return Err(format!("主题 {} 记录的类别和实际位置不一致", topic.id));
        }
        Ok(())
    }
}
