use mm_format_xmind::FormatError;
use mm_model::ModelError;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    UnknownCommand(String),
    BadArgs(String),
    ReadOnly(String),
    Model(ModelError),
    Format(FormatError),
    Io(String),
    /// 磁盘上的文件在打开之后被别的程序改过。
    Conflict(String),
    /// 智能体审阅/撤回遇到版本变化、后续人工编辑或无目标 AI 事务。
    ReviewConflict(String),
    /// 有未保存的修改，需要明确放弃才能继续。
    Unsaved,
    NothingToUndo,
    NothingToRedo,
    /// 写出的内容重新读回后和当前文档不一致，没有写入磁盘。
    VerifyFailed,
    /// 外部文件无法导入（格式不对、超过上限等）。
    Import(String),
    /// 程序缺陷。
    Internal(String),
}

impl CommandError {
    /// 供脚本和 Agent 判断的稳定代号。
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownCommand(_) => "unknown-command",
            Self::BadArgs(_) => "bad-args",
            Self::ReadOnly(_) => "read-only",
            Self::Model(_) => "refused",
            Self::Format(_) => "format",
            Self::Io(_) => "io",
            Self::Conflict(_) | Self::ReviewConflict(_) => "conflict",
            Self::Unsaved => "unsaved",
            Self::NothingToUndo => "nothing-to-undo",
            Self::NothingToRedo => "nothing-to-redo",
            Self::VerifyFailed => "verify-failed",
            Self::Import(_) => "import-failed",
            Self::Internal(_) => "internal",
        }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand(id) => write!(f, "没有这个命令：{id}"),
            Self::BadArgs(e) => write!(f, "参数有误：{e}"),
            Self::ReadOnly(reason) => write!(f, "文件只读，不能修改：{reason}"),
            Self::Model(e) => write!(f, "{e}"),
            Self::Format(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "读写失败：{e}"),
            Self::Conflict(path) => {
                write!(
                    f,
                    "{path} 在打开之后被其他程序改过，为避免覆盖请另存为新文件"
                )
            }
            Self::ReviewConflict(reason) => write!(f, "无法执行智能体审阅操作：{reason}"),
            Self::Unsaved => write!(f, "有未保存的修改；确认放弃请加 discardChanges: true"),
            Self::NothingToUndo => write!(f, "没有可以撤销的操作"),
            Self::NothingToRedo => write!(f, "没有可以重做的操作"),
            Self::VerifyFailed => write!(f, "写出的内容读回后与当前文档不一致，已放弃保存"),
            Self::Import(e) => write!(f, "无法导入：{e}"),
            Self::Internal(e) => write!(f, "内部错误：{e}"),
        }
    }
}

impl std::error::Error for CommandError {}

impl From<ModelError> for CommandError {
    fn from(e: ModelError) -> Self {
        Self::Model(e)
    }
}

impl From<FormatError> for CommandError {
    fn from(e: FormatError) -> Self {
        match e {
            FormatError::ReadOnly(reason) => Self::ReadOnly(reason),
            other => Self::Format(other),
        }
    }
}

impl From<mm_import::ImportError> for CommandError {
    fn from(e: mm_import::ImportError) -> Self {
        Self::Import(e.to_string())
    }
}

impl From<std::io::Error> for CommandError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}
