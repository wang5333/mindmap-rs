use mm_model::Op;

/// 事务来源：用于区分人工编辑与智能体编辑，防止 AI 审阅撤回误伤人工改动。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TxnOrigin {
    User,
    Ai,
}

/// 智能体事务的审阅状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReviewStatus {
    Pending,
    Accepted,
}

impl ReviewStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
        }
    }
}

/// 一次命令产生的全部操作。`backward[i]` 是 `forward[i]` 的逆操作。
#[derive(Default)]
pub(crate) struct Txn {
    pub forward: Vec<Op>,
    pub backward: Vec<Op>,
}

pub(crate) struct Entry {
    pub command_id: &'static str,
    pub label: &'static str,
    pub origin: TxnOrigin,
    pub base_state: u64,
    pub review: ReviewStatus,
    pub txn: Txn,
    serial: u64,
}

impl Entry {
    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn txn_id(&self) -> String {
        format!("ai-txn-{}", self.serial)
    }
}

/// 撤销和重做栈。一条命令对应一个条目，一次撤销整条命令。
#[derive(Default)]
pub(crate) struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    last_serial: u64,
}

impl History {
    pub fn push(
        &mut self,
        command_id: &'static str,
        label: &'static str,
        origin: TxnOrigin,
        txn: Txn,
    ) -> u64 {
        let base_state = self.state();
        self.last_serial += 1;
        let serial = self.last_serial;
        self.redo.clear();
        self.undo.push(Entry {
            command_id,
            label,
            origin,
            base_state,
            review: ReviewStatus::Pending,
            txn,
            serial,
        });
        serial
    }

    /// 标识文档当前内容的编号。撤销回到保存时的状态后，编号也回到保存时的值，
    /// 所以「改了再撤销」不算有未保存的修改。
    pub fn state(&self) -> u64 {
        self.undo.last().map_or(0, |e| e.serial)
    }
}
