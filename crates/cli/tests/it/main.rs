#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_session::Session;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mm-cli-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(session: &mut Session, id: &str, args: Value) -> Value {
    let Value::Object(map) = args else {
        panic!("参数必须是 JSON 对象")
    };
    session
        .run(id, &map)
        .unwrap_or_else(|e| panic!("{id} 失败：{e}"))
}

fn write_document(path: &str, title: &str, child: &str) {
    let mut s = Session::blank_seeded(1);
    let root = run(&mut s, "doc.stats", json!({}))["sheets"][0]["rootTopic"]
        .as_str()
        .unwrap()
        .to_string();
    run(
        &mut s,
        "topic.setTitle",
        json!({"topic": root, "title": title}),
    );
    if !child.is_empty() {
        run(
            &mut s,
            "topic.addChild",
            json!({"parent": root, "title": child}),
        );
    }
    run(&mut s, "file.saveAs", json!({"path": path}));
}

fn mm(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mm"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn run_save_writes_every_dirty_tab() {
    let dir = TempDir::new("save-tabs");
    let a = dir.path("a.xmind");
    let b = dir.path("b.xmind");
    write_document(&a, "甲根", "待剪切");
    write_document(&b, "乙根", "");

    let cut = run(
        &mut Session::open(Path::new(&a)).unwrap(),
        "doc.search",
        json!({"text": "待剪切"}),
    )[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b_root = run(
        &mut Session::open(Path::new(&b)).unwrap(),
        "doc.stats",
        json!({}),
    )["sheets"][0]["rootTopic"]
        .as_str()
        .unwrap()
        .to_string();
    let cut_cmd = format!("edit.cut {}", json!({"topic": cut}));
    let open_cmd = format!("file.open {}", json!({"path": b}));
    let paste_cmd = format!("edit.paste {}", json!({"topic": b_root}));

    let out = mm(&[
        "run",
        &a,
        "--save",
        "-c",
        &cut_cmd,
        "-c",
        "file.newTab",
        "-c",
        &open_cmd,
        "-c",
        &paste_cmd,
        "-c",
        "window.prevTab",
    ]);
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"ok\":true"), "{text}");
    assert!(!text.contains("\"ok\":false"), "{text}");

    assert_eq!(
        Session::open(Path::new(&b)).unwrap().doc().live_count(),
        2,
        "B 上粘贴的主题落盘了"
    );
    assert_eq!(
        Session::open(Path::new(&a)).unwrap().doc().live_count(),
        1,
        "A 上的剪切也落盘了"
    );
}

#[test]
fn run_save_refuses_a_dirty_tab_without_a_path() {
    let dir = TempDir::new("save-untitled");
    let a = dir.path("a.xmind");
    write_document(&a, "甲根", "");
    let before = std::fs::read(&a).unwrap();

    let out = mm(&["run", &a, "--save", "-c", "file.newTab", "-c", "sheet.add"]);
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"ok\":false"), "{text}");
    assert!(text.contains("没有保存位置"), "{text}");
    assert_eq!(std::fs::read(&a).unwrap(), before, "不会只保存一部分");
}

#[test]
fn cli_cloud_persists_real_package_across_process_restarts() {
    let dir = TempDir::new("cli-cloud-persist");
    let cloud_root = dir.path("cloud-vault");
    let src = dir.path("source.xmind");
    let downloaded = dir.path("restored.xmind");
    write_document(&src, "CLI持久化测试", "跨进程子节点");

    // 进程 1：上传完整导图到云端
    let out1 = Command::new(env!("CARGO_BIN_EXE_mm"))
        .env("MINDMAP_CLOUD_ROOT", &cloud_root)
        .args([
            "run",
            &src,
            "-c",
            r#"cloud.saveToCloud {"title":"重启验证导图"}"#,
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out1.stdout),
        String::from_utf8_lossy(&out1.stderr)
    );
    let line1: Value = serde_json::from_str(
        String::from_utf8_lossy(&out1.stdout)
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(line1["ok"], true);
    let file_id = line1["result"]["fileId"].as_str().unwrap().to_string();

    // 进程 2：完全重启 CLI，列出云端文件并下载还原
    let dl_cmd = format!(
        r#"cloud.myWorks {{"action":"download","fileId":"{file_id}","path":"{}"}}"#,
        downloaded.replace('\\', "\\\\")
    );
    let out2 = Command::new(env!("CARGO_BIN_EXE_mm"))
        .env("MINDMAP_CLOUD_ROOT", &cloud_root)
        .args([
            "run",
            "-c",
            r#"cloud.myWorks {"action":"list"}"#,
            "-c",
            &dl_cmd,
        ])
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out2.stdout),
        String::from_utf8_lossy(&out2.stderr)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&out2.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["result"]["count"], 1);
    assert_eq!(lines[0]["result"]["files"][0]["title"], "重启验证导图");
    assert_eq!(lines[1]["result"]["verified"], true);

    let reopened = Session::open(Path::new(&downloaded)).unwrap();
    assert_eq!(reopened.doc().live_count(), 2);
}

/// P1 #493 佐证：真实 `mm mcp` 进程经 stdio 完成 JSON-RPC 握手、工具发现、
/// 导图写入、读取验证与错误路径——全部真实进程间交互，不依赖外网。
#[test]
fn p1_mm_mcp_stdio_end_to_end_real_process() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_mm"))
        .args(["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());

    let send = |stdin: &mut dyn Write, msg: Value| {
        writeln!(stdin, "{}", msg).unwrap();
        stdin.flush().unwrap();
    };
    let mut lines = stdout.lines();
    let recv = |lines: &mut std::io::Lines<BufReader<std::process::ChildStdout>>| -> Value {
        let line = lines.next().unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    };

    // 1. initialize 握手：真实协议版本与工具能力
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "clientInfo": {"name": "test", "version": "0"}, "capabilities": {}}}),
    );
    let init = recv(&mut lines);
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert_eq!(init["result"]["serverInfo"]["name"], "mindmap");
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("mindmap_run")
    );

    // 2. tools/list：恰好两个工具，schema 真实完整
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    let tools = recv(&mut lines);
    let list = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    let names: Vec<&str> = list.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"mindmap_commands"));
    assert!(names.contains(&"mindmap_run"));

    // 3. 经 mindmap_commands 发现真实命令注册表
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "mindmap_commands", "arguments": {"filter": "topic.addChild"}}}),
    );
    let cmds = recv(&mut lines);
    let text = cmds["result"]["content"][0]["text"].as_str().unwrap();
    let discovered: Value = serde_json::from_str(text).unwrap();
    assert!(
        discovered["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == "topic.addChild"),
        "命令发现必须返回真实注册表条目：{text}"
    );

    // 4. mindmap_run：新建→取大纲→加子主题→读回验证真实文档状态
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "mindmap_run", "arguments": {"commands": [
            {"id": "doc.stats"},
            {"id": "doc.outline"}
        ]}}}),
    );
    let ran = recv(&mut lines);
    let text = ran["result"]["content"][0]["text"].as_str().unwrap();
    let results: Value = serde_json::from_str(text).unwrap();
    let root_id = results["results"][1]["result"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!root_id.is_empty());
    assert_eq!(results["results"][1]["ok"], true);

    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "mindmap_run", "arguments": {"commands": [
            {"id": "topic.addChild", "args": {"parent": root_id, "title": "MCP新增分支"}},
            {"id": "doc.outline"}
        ]}}}),
    );
    let ran2 = recv(&mut lines);
    let text2 = ran2["result"]["content"][0]["text"].as_str().unwrap();
    let results2: Value = serde_json::from_str(text2).unwrap();
    let outline = results2["results"][1]["result"].as_array().unwrap();
    assert!(
        outline.iter().any(|row| row["title"] == "MCP新增分支"),
        "真实写入必须可读回：{text2}"
    );

    // 5. 错误路径：未知命令真实报错且批次停止
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "mindmap_run", "arguments": {"commands": [
            {"id": "no.suchCommand", "args": {}},
            {"id": "doc.stats"}
        ]}}}),
    );
    let err_resp = recv(&mut lines);
    assert!(
        err_resp["result"]["isError"] == true
            || err_resp.get("error").is_some_and(Value::is_object),
        "未知命令必须报错：{err_resp}"
    );

    // 6. 未知工具名与畸形 JSON 的真实协议错误
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "nope", "arguments": {}}}),
    );
    let bad_tool = recv(&mut lines);
    assert!(
        bad_tool.get("error").is_some_and(Value::is_object),
        "未知工具必须协议级报错"
    );

    writeln!(stdin, "not-json").unwrap();
    stdin.flush().unwrap();
    let parse_err = recv(&mut lines);
    assert_eq!(
        parse_err["error"]["code"], -32700,
        "畸形 JSON 必须是 -32700"
    );

    drop(stdin);
    let _ = child.wait();
}

/// P1 #493 佐证：`mm commands --json` 真实导出注册表，供 Agent 使用包离线发现。
#[test]
fn p1_mm_commands_json_export_is_real_registry() {
    let out = mm(&["commands", "--json"]);
    assert!(out.status.success(), "mm commands --json 必须成功");
    let text = String::from_utf8_lossy(&out.stdout);
    let parsed: Value = serde_json::from_str(&text).expect("输出必须是合法 JSON");
    let arr = parsed.as_array().unwrap();
    assert!(arr.len() > 100, "注册表必须有 100+ 条命令：{}", arr.len());
    let spec = arr
        .iter()
        .find(|c| c["id"] == "topic.addChild")
        .expect("必须包含 topic.addChild");
    assert!(spec["title"].as_str().unwrap().len() > 4);
    assert!(
        spec["params"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "parent"),
        "参数文档必须真实完整：{spec}"
    );
    // ai.* 开放命令也真实存在（Agent 可发现开放 AI 管线）
    assert!(arr.iter().any(|c| c["id"] == "ai.provider"));
    assert!(arr.iter().any(|c| c["id"] == "ai.agent"));
}
