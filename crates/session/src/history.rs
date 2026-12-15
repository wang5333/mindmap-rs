use mm_model::Op;

/// 一次命令产生的全部操作。`backward[i]` 是 `forward[i]` 的逆操作。
#[derive(Default)]
pub(crate) struct Txn {
    pub forward: Vec<Op>,
    pub backward: Vec<Op>,
}

pub(crate) struct Entry {
    pub label: &'static str,
    pub txn: Txn,
    serial: u64,
}

/// 撤销和重做栈。一条命令对应一个条目，一次撤销整条命令。
#[derive(Default)]
pub(crate) struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    last_serial: u64,
}

impl History {
    pub fn push(&mut self, label: &'static str, txn: Txn) {
        self.last_serial += 1;
        self.redo.clear();
        self.undo.push(Entry {
            label,
            txn,
            serial: self.last_serial,
        });
    }

    /// 标识文档当前内容的编号。撤销回到保存时的状态后，编号也回到保存时的值，
    /// 所以「改了再撤销」不算有未保存的修改。
    pub fn state(&self) -> u64 {
        self.undo.last().map_or(0, |e| e.serial)
    }
}
