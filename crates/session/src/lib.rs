//! 编辑会话：一个打开的文档，加上命令、事务、撤销重做和安全保存。
//!
//! 界面、命令行和 Agent 都只通过 [`Session::run`] 执行 [`commands::registry`]
//! 里登记的命令，走同一套校验。每条编辑命令是一个事务：要么全部生效并记入
//! 撤销历史，要么文档保持原样。

pub mod commands;
mod error;
mod history;
mod ids;
mod store;

pub use commands::{Args, CommandSpec, Effect, ParamKind, ParamSpec};
pub use error::CommandError;
pub use mm_format_xmind::{Access, Diagnostic, Generation};

use history::{History, Txn};
use ids::IdSource;
use mm_format_xmind::{DEFAULT_STRUCTURE, Opened, Package, root_topic_extra, sheet_extra};
use mm_model::{Document, Op, Sheet, Topic, TopicKey};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct Session {
    doc: Document,
    package: Package,
    /// 文件内容无法识别时为 `false`：文档是空的，只能原样另存。
    readable: bool,
    diagnostics: Vec<Diagnostic>,
    path: Option<PathBuf>,
    history: History,
    saved_state: u64,
    ids: IdSource,
    txn: Option<Txn>,
}

impl Session {
    /// 新建一个只有中心主题的文档。
    pub fn blank() -> Self {
        Self::blank_with(IdSource::from_clock())
    }

    /// 同 [`Session::blank`]，但生成的 ID 由种子决定，供测试使用。
    pub fn blank_seeded(seed: u64) -> Self {
        Self::blank_with(IdSource::seeded(seed))
    }

    fn blank_with(mut ids: IdSource) -> Self {
        let mut doc = Document::new();
        // 空文档里不可能有 ID 冲突；万一失败，得到的是没有画布的文档，命令会如实报错。
        if let Ok(sheet) = new_sheet(&mut doc, &mut ids, "画布 1".into()) {
            let _ = doc.push_sheet(sheet);
        }
        Self {
            doc,
            package: Package::blank(),
            readable: true,
            diagnostics: Vec::new(),
            path: None,
            history: History::default(),
            saved_state: 0,
            ids,
            txn: None,
        }
    }

    pub fn open(path: &Path) -> Result<Self, CommandError> {
        let mut session = Self::from_bytes(std::fs::read(path)?)?;
        session.path = Some(path.to_path_buf());
        Ok(session)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, CommandError> {
        let Opened {
            package,
            document,
            diagnostics,
        } = mm_format_xmind::open(bytes)?;
        Ok(Self {
            readable: document.is_some(),
            doc: document.unwrap_or_default(),
            package,
            diagnostics,
            path: None,
            history: History::default(),
            saved_state: 0,
            ids: IdSource::from_clock(),
            txn: None,
        })
    }

    /// 让之后生成的 ID 可复现，供测试使用。
    pub fn reseed(&mut self, seed: u64) {
        self.ids = IdSource::seeded(seed);
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    pub fn access(&self) -> &Access {
        self.package.access()
    }

    pub fn generation(&self) -> Generation {
        self.package.generation()
    }

    pub fn package(&self) -> &Package {
        &self.package
    }

    pub fn is_readable(&self) -> bool {
        self.readable
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_dirty(&self) -> bool {
        self.history.state() != self.saved_state
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// 执行一条登记过的命令。
    pub fn run(&mut self, id: &str, args: &Args) -> Result<Value, CommandError> {
        let spec =
            commands::find(id).ok_or_else(|| CommandError::UnknownCommand(id.to_string()))?;
        spec.check_args(args)?;
        if spec.effect != Effect::Edit {
            return (spec.run)(self, args);
        }
        if let Access::ReadOnly(reason) = self.package.access() {
            return Err(CommandError::ReadOnly(reason.clone()));
        }
        self.txn = Some(Txn::default());
        let result = (spec.run)(self, args);
        let txn = self.txn.take().unwrap_or_default();
        match result {
            Ok(value) => {
                if !txn.forward.is_empty() {
                    self.history.push(spec.title, txn);
                }
                Ok(value)
            }
            Err(error) => {
                for op in txn.backward.into_iter().rev() {
                    self.doc
                        .apply(op)
                        .map_err(|e| CommandError::Internal(format!("回滚失败：{e}")))?;
                }
                Err(error)
            }
        }
    }

    // ---- 以下供命令实现使用 ----

    /// 在当前事务里应用一个操作。
    pub(crate) fn apply(&mut self, op: Op) -> Result<(), CommandError> {
        if self.txn.is_none() {
            return Err(CommandError::Internal("在事务之外修改文档".into()));
        }
        let inverse = self.doc.apply(op.clone())?;
        if let Some(txn) = self.txn.as_mut() {
            txn.forward.push(op);
            txn.backward.push(inverse);
        }
        Ok(())
    }

    /// 分配一个还没接入文档的新主题。
    pub(crate) fn new_topic(&mut self, title: String) -> Result<(TopicKey, String), CommandError> {
        let id = self.ids.next(&self.doc);
        let key = self.doc.create(Topic::new(id.clone(), Some(title)))?;
        Ok((key, id))
    }

    pub(crate) fn new_sheet(&mut self, title: String) -> Result<Sheet, CommandError> {
        Ok(new_sheet(&mut self.doc, &mut self.ids, title)?)
    }

    pub(crate) fn undo(&mut self) -> Result<&'static str, CommandError> {
        let entry = self.history.undo.pop().ok_or(CommandError::NothingToUndo)?;
        for op in entry.txn.backward.iter().rev() {
            self.doc
                .apply(op.clone())
                .map_err(|e| CommandError::Internal(format!("撤销失败：{e}")))?;
        }
        let label = entry.label;
        self.history.redo.push(entry);
        Ok(label)
    }

    pub(crate) fn redo(&mut self) -> Result<&'static str, CommandError> {
        let entry = self.history.redo.pop().ok_or(CommandError::NothingToRedo)?;
        for op in &entry.txn.forward {
            self.doc
                .apply(op.clone())
                .map_err(|e| CommandError::Internal(format!("重做失败：{e}")))?;
        }
        let label = entry.label;
        self.history.undo.push(entry);
        Ok(label)
    }

    pub(crate) fn replace_with(&mut self, other: Session) {
        *self = other;
    }

    /// 保存到 `path`。返回是否真的写了磁盘。
    ///
    /// - 没有改动的文档原样写回打开时的字节。
    /// - 有改动时先在内存里写出、重新读回并与当前文档比较，一致才落盘。
    /// - 目标就是当前文件时，先确认它没有被别的程序改过。
    pub(crate) fn save_to(&mut self, path: &Path, overwrite: bool) -> Result<bool, CommandError> {
        let same_file = self.path.as_deref() == Some(path);
        match std::fs::read(path) {
            Ok(on_disk) if same_file => {
                if Some(on_disk.as_slice()) != self.package.source() {
                    return Err(CommandError::Conflict(path.display().to_string()));
                }
                if !self.is_dirty() {
                    return Ok(false);
                }
            }
            Ok(_) if !overwrite => {
                return Err(CommandError::BadArgs(format!(
                    "{} 已存在；确认覆盖请加 overwrite: true",
                    path.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }

        if let (false, Some(source)) = (self.is_dirty(), self.package.source()) {
            store::write_atomic(path, source)?;
        } else {
            let bytes = self.package.write(&self.doc)?;
            let reopened = mm_format_xmind::open(bytes.clone())?;
            if !reopened
                .document
                .as_ref()
                .is_some_and(|d| d.content_eq(&self.doc))
            {
                return Err(CommandError::VerifyFailed);
            }
            store::write_atomic(path, &bytes)?;
            self.package = reopened.package;
        }
        self.path = Some(path.to_path_buf());
        self.saved_state = self.history.state();
        Ok(true)
    }
}

fn new_sheet(
    doc: &mut Document,
    ids: &mut IdSource,
    title: String,
) -> Result<Sheet, mm_model::ModelError> {
    let mut root = Topic::new(ids.next(doc), Some("中心主题".into()));
    root.structure = Some(DEFAULT_STRUCTURE.into());
    root.extra = root_topic_extra();
    let root = doc.create(root)?;
    Ok(Sheet {
        id: ids.next(doc),
        title: Some(title),
        root,
        extra: sheet_extra(),
    })
}
