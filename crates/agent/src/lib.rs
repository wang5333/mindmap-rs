//! 给 AI Agent 用的接口。
//!
//! 软件的每个功能都是一条登记在册的命令，Agent 和界面调用的是同一条。
//! 这里提供两样东西：
//!
//! - [`mcp`]：MCP 服务。任何支持 MCP 的 Agent 都能接进来，不绑定某一家。
//! - [`bridge`]：连到正在运行的窗口的通道，Agent 的修改会立刻出现在窗口里，
//!   用户可以在窗口里撤销。
//!
//! 两者都通过 [`Host`] 执行命令，所以「不开窗口直接改文件」和「控制打开的窗口」
//! 对 Agent 来说是同一套工具。

pub mod bridge;
pub mod mcp;

use mm_session::{Args, CommandError, Session};
use serde_json::Value;

/// 命令执行失败。`code` 是稳定的代号，供 Agent 判断怎么办。
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl From<CommandError> for Failure {
    fn from(error: CommandError) -> Self {
        Self::new(error.code(), error.to_string())
    }
}

/// 能执行命令的一方：自己持有的文档，或者远处的窗口。
pub trait Host {
    fn run(&mut self, id: &str, args: &Args) -> Result<Value, Failure>;
}

impl Host for Session {
    fn run(&mut self, id: &str, args: &Args) -> Result<Value, Failure> {
        Session::run_as_agent(self, id, args).map_err(Failure::from)
    }
}
