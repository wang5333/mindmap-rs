//! `mm`：没有窗口的入口。
//!
//! 所有编辑都通过 `mm run` 执行会话层登记的命令，和将来的界面、MCP 走同一条路。

use mm_format_xmind::{Access, Generation, package_diff};
use mm_session::{Args, CommandError, Session, commands};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
mm：无界面的导图工具

用法：
  mm inspect <文件>                 查看文件包、画布、注意事项和尚未建模的字段
  mm outline <文件> [--sheet N]     打印大纲
  mm roundtrip <文件>               检查重写之后内容是否完全保留
  mm render <文件> <输出.svg> [--sheet N] [--overwrite]
  mm commands [--json]              列出全部命令
  mm run [<文件>] [选项] -c '<命令> <JSON 参数>' ...
      不给文件时从空白文档开始。
      -c '<命令> [JSON]'   执行一条命令，可重复
      --stdin              从标准输入逐行读取命令（每行：命令 [JSON]）
      --out <路径>         全部成功后另存到这里
      --save               全部成功后保存所有有路径且有修改的标签页
      --overwrite          --out 的目标已存在时覆盖
      每条命令输出一行 JSON。任何一条失败就停止，不保存。

  mm mcp [<文件>]                   MCP 服务，给 AI Agent 用（标准输入输出）
      --attach             命令在正在运行的窗口里执行，改动立刻显示
      接入方法见 docs/agents.md。

示例：
  mm run 计划.xmind --out 新计划.xmind \\
     -c 'topic.setTitle {\"topic\":\"<ID>\",\"title\":\"第三版\"}' -c 'edit.undo' -c 'edit.redo'
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("inspect") => inspect(&args[1..]),
        Some("outline") => outline(&args[1..]),
        Some("roundtrip") => roundtrip(&args[1..]),
        Some("render") => render(&args[1..]),
        Some("commands") => list_commands(&args[1..]),
        Some("run") => run(&args[1..]),
        Some("mcp") => mcp(&args[1..]),
        Some("help" | "--help" | "-h") | None => {
            print!("{USAGE}");
            Ok(true)
        }
        Some(other) => Err(format!("没有这个子命令：{other}\n\n{USAGE}")),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// 选项名和它的值；不带值的选项值为空。
type Options = Vec<(String, String)>;

/// 把参数分成位置参数和选项。`valued` 里的选项后面跟一个值。
fn split_args(args: &[String], valued: &[&str]) -> Result<(Vec<String>, Options), String> {
    let mut positional = Vec::new();
    let mut options = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if valued.contains(&arg.as_str()) {
            let value = iter.next().ok_or_else(|| format!("{arg} 后面缺少值"))?;
            options.push((arg.clone(), value.clone()));
        } else if arg.starts_with('-') && arg.len() > 1 {
            options.push((arg.clone(), String::new()));
        } else {
            positional.push(arg.clone());
        }
    }
    Ok((positional, options))
}

fn has(options: &[(String, String)], name: &str) -> bool {
    options.iter().any(|(k, _)| k == name)
}

fn value<'a>(options: &'a [(String, String)], name: &str) -> Option<&'a str> {
    options
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn default_cli_cloud_dir() -> Option<std::path::PathBuf> {
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(
            std::path::PathBuf::from(home)
                .join(".mindmap-rs")
                .join("cloud-store"),
        );
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return Some(
            std::path::PathBuf::from(appdata)
                .join("mindmap-rs")
                .join("cloud-store"),
        );
    }
    None
}

fn attach_cli_persistence(session: &mut Session) {
    if let Some(dir) = default_cli_cloud_dir() {
        let _ = session.set_cloud_store_root(dir);
    }
}

fn open(path: &str) -> Result<Session, String> {
    let mut s = Session::open(Path::new(path)).map_err(|e| format!("打不开 {path}：{e}"))?;
    attach_cli_persistence(&mut s);
    Ok(s)
}

fn args_of(pairs: &[(&str, Value)]) -> Args {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

fn sheet_option(options: &[(String, String)]) -> Result<Option<Value>, String> {
    match value(options, "--sheet") {
        None => Ok(None),
        Some(text) => match text.parse::<u64>() {
            Ok(n) => Ok(Some(json!(n))),
            Err(_) => Ok(Some(json!(text))),
        },
    }
}

fn inspect(args: &[String]) -> Result<bool, String> {
    let (positional, _) = split_args(args, &[])?;
    let [path] = positional.as_slice() else {
        return Err("用法：mm inspect <文件>".into());
    };
    let session = open(path)?;
    println!("文件　　{path}");
    println!(
        "格式　　{}",
        match session.generation() {
            Generation::Json => "现代 JSON 格式",
            Generation::LegacyXml => "早期 XML 格式",
            Generation::Unknown => "无法识别",
        }
    );
    match session.access() {
        Access::Editable => println!("权限　　可编辑"),
        Access::ReadOnly(reason) => println!("权限　　只读（{reason}）"),
    }

    println!("\n文件包条目");
    for entry in session.package().entries() {
        println!("  {:>10} 字节  {}", entry.size, entry.name);
    }

    let doc = session.doc();
    println!(
        "\n画布（共 {} 张，{} 个主题）",
        doc.sheets().len(),
        doc.live_count()
    );
    for (i, sheet) in doc.sheets().iter().enumerate() {
        let root = doc.topic(sheet.root);
        println!(
            "  {i}  {}　{} 个主题　结构 {}",
            sheet.title.as_deref().unwrap_or("（无标题）"),
            doc.walk(sheet.root).count(),
            root.and_then(|t| t.structure.as_deref())
                .unwrap_or("（未指定）")
        );
    }

    if !session.diagnostics().is_empty() {
        println!("\n注意事项");
        for notice in session.diagnostics() {
            println!("  {}", notice.message);
        }
    }

    // 这些字段会原样保留，但软件还不理解它们。真实样本里出现得多的，就是下一步该建模的。
    let mut sheet_fields: BTreeMap<&str, usize> = BTreeMap::new();
    let mut topic_fields: BTreeMap<&str, usize> = BTreeMap::new();
    for sheet in doc.sheets() {
        for key in sheet.extra.keys() {
            *sheet_fields.entry(key).or_default() += 1;
        }
        for key in doc.walk(sheet.root) {
            for name in doc.topic(key).into_iter().flat_map(|t| t.extra.keys()) {
                *topic_fields.entry(name).or_default() += 1;
            }
        }
    }
    for (label, fields) in [("画布", sheet_fields), ("主题", topic_fields)] {
        if !fields.is_empty() {
            println!("\n{label}上原样保留、尚未建模的字段");
            for (name, count) in fields {
                println!("  {count:>8} 处  {name}");
            }
        }
    }
    Ok(true)
}

fn outline(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &["--sheet"])?;
    let [path] = positional.as_slice() else {
        return Err("用法：mm outline <文件> [--sheet N]".into());
    };
    let mut session = open(path)?;
    let mut call = Args::new();
    if let Some(sheet) = sheet_option(&options)? {
        call.insert("sheet".into(), sheet);
    }
    let rows = session
        .run("doc.outline", &call)
        .map_err(|e| e.to_string())?;
    for row in rows.as_array().into_iter().flatten() {
        let depth = row["depth"].as_u64().unwrap_or(0) as usize;
        let mut line = format!(
            "{}{}",
            "  ".repeat(depth),
            row["title"]
                .as_str()
                .unwrap_or("（无标题）")
                .replace('\n', " ⏎ ")
        );
        if let Some(kind) = row["kind"].as_str() {
            line.push_str(&format!("　〔{kind}〕"));
        }
        if row["folded"].as_bool() == Some(true) {
            line.push_str("　〔已折叠〕");
        }
        println!("{line}");
    }
    Ok(true)
}

fn roundtrip(args: &[String]) -> Result<bool, String> {
    let (positional, _) = split_args(args, &[])?;
    let [path] = positional.as_slice() else {
        return Err("用法：mm roundtrip <文件>".into());
    };
    let original = std::fs::read(path).map_err(|e| format!("读不了 {path}：{e}"))?;
    let opened = mm_format_xmind::open(original.clone()).map_err(|e| e.to_string())?;
    println!("原样另存　未改动时直接写回原始字节，逐字节相同");

    let Some(doc) = &opened.document else {
        println!("重写检查　跳过：内容无法识别，文件只读");
        return Ok(true);
    };
    if let Access::ReadOnly(reason) = opened.package.access() {
        println!("重写检查　跳过：文件只读（{reason}）");
        return Ok(true);
    }
    let rewritten = opened.package.write(doc).map_err(|e| e.to_string())?;
    let differences = package_diff(&original, &rewritten, 20).map_err(|e| e.to_string())?;
    let reread = mm_format_xmind::open(rewritten).map_err(|e| e.to_string())?;
    let same_model = reread.document.as_ref().is_some_and(|d| d.content_eq(doc));

    if differences.is_empty() && same_model {
        println!(
            "重写检查　通过：{} 个主题、{} 个条目，重写后内容完全一致",
            doc.live_count(),
            opened.package.entries().len()
        );
        Ok(true)
    } else {
        println!("重写检查　失败");
        for line in &differences {
            println!("  {line}");
        }
        if !same_model {
            println!("  重写后的文件读回来与原文档不一致");
        }
        Ok(false)
    }
}

fn render(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &["--sheet"])?;
    let [path, output] = positional.as_slice() else {
        return Err("用法：mm render <文件> <输出.svg> [--sheet N] [--overwrite]".into());
    };
    let mut session = open(path)?;
    let mut call = args_of(&[
        ("path", json!(output)),
        ("overwrite", json!(has(&options, "--overwrite"))),
    ]);
    if let Some(sheet) = sheet_option(&options)? {
        call.insert("sheet".into(), sheet);
    }
    let result = session
        .run("file.export.svg", &call)
        .map_err(|e| e.to_string())?;
    println!("已导出 {output}（{} 个主题）", result["topics"]);
    if let Some(structure) = result["unsupportedStructure"].as_str() {
        println!("注意：结构 {structure} 还没有实现，暂按思维导图排布");
    }
    if result["skippedTopics"].as_u64().unwrap_or(0) > 0 {
        println!(
            "注意：{} 个概要、标注或自由主题还不会画，没有出现在图里",
            result["skippedTopics"]
        );
    }
    Ok(true)
}

fn list_commands(args: &[String]) -> Result<bool, String> {
    let (_, options) = split_args(args, &[])?;
    if has(&options, "--json") {
        let all: Vec<Value> = commands::registry().iter().map(|c| c.describe()).collect();
        println!("{}", Value::Array(all));
        return Ok(true);
    }
    for command in commands::registry() {
        let params: Vec<String> = command
            .params
            .iter()
            .map(|p| match p.required {
                true => p.name.to_string(),
                false => format!("[{}]", p.name),
            })
            .collect();
        println!("{:<18} {}　{}", command.id, command.title, params.join(" "));
    }
    Ok(true)
}

fn run(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &["-c", "--out"])?;
    let mut session = match positional.as_slice() {
        [] => {
            let mut s = Session::blank();
            attach_cli_persistence(&mut s);
            s
        }
        [path] => open(path)?,
        _ => return Err("mm run 最多接受一个文件".into()),
    };

    let mut lines: Vec<String> = options
        .iter()
        .filter(|(k, _)| k == "-c")
        .map(|(_, v)| v.clone())
        .collect();
    if has(&options, "--stdin") {
        for line in std::io::stdin().lock().lines() {
            let line = line.map_err(|e| format!("读取标准输入失败：{e}"))?;
            if !line.trim().is_empty() {
                lines.push(line);
            }
        }
    }

    let mut out = std::io::stdout().lock();
    let mut emit =
        |line: Value| -> Result<(), String> { writeln!(out, "{line}").map_err(|e| e.to_string()) };
    for line in &lines {
        match execute(&mut session, line) {
            Ok(result) => emit(json!({ "ok": true, "command": line_id(line), "result": result }))?,
            Err(error) => {
                emit(json!({
                    "ok": false,
                    "command": line_id(line),
                    "error": { "code": error.code(), "message": error.to_string() },
                }))?;
                return Ok(false);
            }
        }
    }

    if let Some(path) = value(&options, "--out") {
        let id = "file.saveAs";
        let call = args_of(&[
            ("path", json!(path)),
            ("overwrite", json!(has(&options, "--overwrite"))),
        ]);
        match session.run(id, &call) {
            Ok(result) => emit(json!({ "ok": true, "command": id, "result": result }))?,
            Err(error) => {
                emit(json!({
                    "ok": false,
                    "command": id,
                    "error": { "code": error.code(), "message": error.to_string() },
                }))?;
                return Ok(false);
            }
        }
    } else if has(&options, "--save") {
        match session.save_dirty_tabs() {
            Ok(saved) => {
                let saved: Vec<Value> = saved
                    .iter()
                    .map(|tab| {
                        json!({
                            "index": tab.index,
                            "path": tab.path.display().to_string(),
                            "written": tab.written,
                        })
                    })
                    .collect();
                emit(json!({
                    "ok": true,
                    "command": "file.save",
                    "result": { "saved": saved },
                }))?;
            }
            Err(error) => {
                emit(json!({
                    "ok": false,
                    "command": "file.save",
                    "error": { "code": error.code(), "message": error.to_string() },
                }))?;
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// MCP 服务：从标准输入读请求，往标准输出写回复，直到输入结束。
fn mcp(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &[])?;
    let input = std::io::stdin().lock();
    let output = std::io::stdout().lock();
    let served = if has(&options, "--attach") {
        if !positional.is_empty() {
            return Err("mm mcp --attach 控制的是窗口里打开的文件，不能再指定文件".into());
        }
        let host = mm_agent::bridge::RemoteHost::connect_running()?;
        mm_agent::mcp::Server::attached(host).serve(input, output)
    } else {
        let session = match positional.as_slice() {
            [] => {
                let mut s = Session::blank();
                attach_cli_persistence(&mut s);
                s
            }
            [path] => open(path)?,
            _ => return Err("mm mcp 最多接受一个文件".into()),
        };
        mm_agent::mcp::Server::new(session).serve(input, output)
    };
    served.map_err(|e| format!("MCP 服务中断：{e}"))?;
    Ok(true)
}

fn line_id(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}

/// 一行是「命令 ID」后面跟可选的 JSON 对象。
fn execute(session: &mut Session, line: &str) -> Result<Value, CommandError> {
    let line = line.trim();
    let (id, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let call = match rest.trim() {
        "" => Args::new(),
        text => match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(map)) => map,
            Ok(_) => return Err(CommandError::BadArgs("参数必须是 JSON 对象".into())),
            Err(e) => return Err(CommandError::BadArgs(format!("参数不是有效的 JSON：{e}"))),
        },
    };
    session.run(id, &call)
}
