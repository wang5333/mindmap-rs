//! MCP 服务（Model Context Protocol）。
//!
//! 走标准输入输出：每行一条 JSON-RPC 消息。这里只做协议里和工具有关的部分：
//! `initialize`、`ping`、`tools/list`、`tools/call`。
//!
//! 工具只有两个，而不是每条命令一个：命令有一百多条，全部摊开会占满 Agent 的
//! 上下文。Agent 先用 `mindmap_commands` 查有哪些命令，再用 `mindmap_run` 执行。

use crate::Host;
use mm_session::{Args, commands};
use serde_json::{Value, json};
use std::io::{BufRead, Write};

/// 本服务认识的协议版本，新的在前。
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
这是一个思维导图软件的控制接口，读写 .xmind 文件。\n\
软件的每个功能都是一条命令，界面和这里调用的是同一条。\n\
用法：\n\
1. mindmap_commands 查看有哪些命令和各自的参数（可以用 filter 缩小范围）。\n\
2. mindmap_run 按顺序执行一组命令。常用的开头：file.open 打开文件或 file.new 新建，\n\
   doc.outline 取得每个主题的 ID 和层级。修改主题的命令都用主题 ID 指明对象。\n\
3. 改完用 file.save 或 file.saveAs 保存。edit.undo 可以撤销。\n\
一组命令里有一条失败就停下，后面的不执行；已经执行的不会自动撤销。\n\
命令拒绝执行时会说明原因（例如文件只读、会破坏还不能维护的数据），不要绕过。";

/// 把命令交给 `host` 执行的 MCP 服务。
pub struct Server<H: Host> {
    host: H,
    /// 连到窗口时，说明里要提醒 Agent 对面有人在看。
    attached: bool,
}

impl<H: Host> Server<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            attached: false,
        }
    }

    /// 命令会在一个打开的窗口里执行。
    pub fn attached(host: H) -> Self {
        Self {
            host,
            attached: true,
        }
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    /// 一直读到输入结束。每条回复占一行。
    pub fn serve(&mut self, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.handle(&line) {
                writeln!(output, "{reply}")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    /// 处理一条消息。通知没有回复，返回 `None`。
    pub fn handle(&mut self, message: &str) -> Option<String> {
        let request: Value = match serde_json::from_str(message) {
            Ok(value) => value,
            Err(error) => {
                return Some(
                    failure(Value::Null, -32700, &format!("不是有效的 JSON：{error}")).to_string(),
                );
            }
        };
        // 没有 id 的是通知，不回复。
        let id = request.get("id").cloned()?;
        let method = request.get("method").and_then(Value::as_str);
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let reply = match method {
            Some("initialize") => success(id, self.initialize(&params)),
            Some("ping") => success(id, json!({})),
            Some("tools/list") => success(id, json!({ "tools": tools() })),
            Some("tools/call") => match self.call(&params) {
                Ok(result) => success(id, result),
                Err(message) => failure(id, -32602, &message),
            },
            Some(other) => failure(id, -32601, &format!("不支持的方法：{other}")),
            None => failure(id, -32600, "缺少 method"),
        };
        Some(reply.to_string())
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let version = asked
            .filter(|v| VERSIONS.contains(v))
            .unwrap_or(VERSIONS[0]);
        let mut instructions = INSTRUCTIONS.to_string();
        if self.attached {
            instructions.push_str(
                "\n现在连着的是用户正在使用的窗口：修改会立刻显示给用户，用户也可能同时在编辑。\
                 动手前先用 doc.outline 看当前内容；不要用 file.new、file.open 换掉用户正在看的文件，\
                 除非用户要求。",
            );
        }
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mindmap", "version": env!("CARGO_PKG_VERSION") },
            "instructions": instructions,
        })
    }

    fn call(&mut self, params: &Value) -> Result<Value, String> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or("缺少工具名称")?;
        let empty = Value::Object(Args::new());
        let arguments = params.get("arguments").unwrap_or(&empty);
        match name {
            "mindmap_commands" => Ok(text_result(&list(arguments), false)),
            "mindmap_run" => {
                let calls = arguments
                    .get("commands")
                    .and_then(Value::as_array)
                    .ok_or("mindmap_run 需要 commands 数组")?;
                let (report, failed) = self.run_all(calls);
                Ok(text_result(&report, failed))
            }
            other => Err(format!("没有这个工具：{other}")),
        }
    }

    /// 按顺序执行，遇到失败就停。返回每条的结果，以及有没有失败。
    fn run_all(&mut self, calls: &[Value]) -> (Value, bool) {
        let mut results = Vec::with_capacity(calls.len());
        let mut failed = false;
        for call in calls {
            let id = call.get("id").and_then(Value::as_str).unwrap_or_default();
            let args = match call.get("args") {
                None | Some(Value::Null) => Ok(Args::new()),
                Some(Value::Object(map)) => Ok(map.clone()),
                Some(_) => Err(crate::Failure::new("bad-args", "args 必须是 JSON 对象")),
            };
            match args.and_then(|args| self.host.run(id, &args)) {
                Ok(result) => results.push(json!({ "ok": true, "command": id, "result": result })),
                Err(error) => {
                    results.push(json!({
                        "ok": false,
                        "command": id,
                        "error": { "code": error.code, "message": error.message },
                    }));
                    failed = true;
                    break;
                }
            }
        }
        let skipped = calls.len() - results.len();
        (json!({ "results": results, "skipped": skipped }), failed)
    }
}

fn list(arguments: &Value) -> Value {
    let filter = arguments
        .get("filter")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let found: Vec<Value> = commands::registry()
        .iter()
        .filter(|c| {
            filter.is_empty()
                || c.id.to_lowercase().contains(&filter)
                || c.title.to_lowercase().contains(&filter)
        })
        .map(|c| c.describe())
        .collect();
    json!({ "count": found.len(), "commands": found })
}

fn tools() -> Value {
    json!([
        {
            "name": "mindmap_commands",
            "description": "列出思维导图软件的命令：ID、中文名称、类别（query 只读 / edit 修改文档 / history 撤销重做 / file 读写文件）和参数。命令 ID 按功能分组，前缀如 file.、topic.、edit.、insert.、style.、text.、sheet.、structure.、export.、import.、doc.。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "filter": {
                        "type": "string",
                        "description": "只列出 ID 或名称里含这段文字的命令，例如 topic. 或 导出。不填则列出全部。"
                    }
                }
            }
        },
        {
            "name": "mindmap_run",
            "description": "按顺序执行一组命令，返回每条的结果。有一条失败就停下，后面的不执行（数量在 skipped 里），已执行的不会自动撤销。典型流程：file.open → doc.outline（取主题 ID）→ 若干修改 → file.save。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "commands": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string", "description": "命令 ID，例如 topic.addChild" },
                                "args": { "type": "object", "description": "命令的参数，见 mindmap_commands" }
                            },
                            "required": ["id"]
                        }
                    }
                },
                "required": ["commands"]
            }
        }
    ])
}

fn text_result(value: &Value, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": value.to_string() }],
        "isError": is_error,
    })
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
