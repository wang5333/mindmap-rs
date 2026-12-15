#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_agent::bridge::{Bridge, Endpoint, RemoteHost};
use mm_agent::mcp::Server;
use mm_agent::{Failure, Host};
use mm_session::{Args, Session};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn ask<H: Host>(server: &mut Server<H>, request: Value) -> Value {
    let reply = server.handle(&request.to_string()).expect("应该有回复");
    assert!(!reply.contains('\n'), "一条回复只能占一行");
    serde_json::from_str(&reply).unwrap()
}

/// 调用工具，返回工具结果里的 JSON 和是否出错。
fn call<H: Host>(server: &mut Server<H>, name: &str, arguments: Value) -> (Value, bool) {
    let reply = ask(
        server,
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
               "params": {"name": name, "arguments": arguments}}),
    );
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().expect("文本结果");
    (
        serde_json::from_str(text).unwrap(),
        result["isError"].as_bool().unwrap(),
    )
}

#[test]
fn handshake_announces_tools_and_keeps_the_clients_protocol_version() {
    let mut server = Server::new(Session::blank_seeded(1));
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                          "clientInfo": {"name": "t", "version": "0"}}}),
    );
    assert_eq!(reply["id"], 1);
    assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
    assert!(
        reply["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("mindmap_run")
    );

    // 不认识的版本回退到本服务支持的最新版。
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 2, "method": "initialize",
               "params": {"protocolVersion": "1999-01-01"}}),
    );
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");

    assert!(
        server
            .handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none(),
        "通知不回复"
    );

    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
    );
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["mindmap_commands", "mindmap_run"]);
    for tool in reply["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
}

#[test]
fn an_agent_can_discover_commands_then_build_and_read_a_map() {
    let mut server = Server::new(Session::blank_seeded(1));

    let (all, _) = call(&mut server, "mindmap_commands", json!({}));
    assert_eq!(
        all["count"].as_u64().unwrap() as usize,
        mm_session::commands::registry().len(),
        "每条登记的命令 Agent 都看得到"
    );
    let (found, _) = call(
        &mut server,
        "mindmap_commands",
        json!({"filter": "topic.addChild"}),
    );
    let params = &found["commands"][0]["params"];
    assert!(
        params
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "parent")
    );

    let (outline, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "file.new"}, {"id": "doc.outline"}]}),
    );
    assert!(!failed);
    let root = outline["results"][1]["result"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [
            {"id": "topic.addChild", "args": {"parent": root, "title": "Agent 加的"}},
            {"id": "doc.outline"},
        ]}),
    );
    assert!(!failed);
    let titles: Vec<&str> = report["results"][1]["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert!(titles.contains(&"Agent 加的"));
    assert!(server.host().can_undo(), "Agent 的修改和用户的一样能撤销");
}

#[test]
fn a_failing_command_stops_the_batch_and_is_reported_as_a_tool_error() {
    let mut server = Server::new(Session::blank_seeded(1));
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [
            {"id": "file.new"},
            {"id": "topic.delete", "args": {"topic": "不存在"}},
            {"id": "doc.outline"},
        ]}),
    );
    assert!(failed);
    assert_eq!(report["results"].as_array().unwrap().len(), 2);
    assert_eq!(report["results"][1]["ok"], false);
    assert!(report["results"][1]["error"]["code"].is_string());
    assert_eq!(report["skipped"], 1, "失败之后的命令不执行");
}

#[test]
fn protocol_errors_use_json_rpc_error_codes() {
    let mut server = Server::new(Session::blank_seeded(1));
    let reply: Value = serde_json::from_str(&server.handle("{不是 JSON").unwrap()).unwrap();
    assert_eq!(reply["error"]["code"], -32700);
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
    );
    assert_eq!(reply["error"]["code"], -32601);
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "没有"}}),
    );
    assert_eq!(reply["error"]["code"], -32602);
}

#[test]
fn serve_reads_lines_until_the_input_ends() {
    let mut server = Server::new(Session::blank_seeded(1));
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n",
    );
    let mut output = Vec::new();
    server.serve(input.as_bytes(), &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert_eq!(
        text.lines().count(),
        2,
        "两条请求两条回复，通知和空行没有回复"
    );
}

/// 模拟窗口的界面线程：有请求时醒来，用自己的文档执行。
fn window() -> (
    Endpoint,
    std::thread::JoinHandle<()>,
    Arc<AtomicUsize>,
    tempdir::Dir,
) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let mut bridge = Bridge::listen(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    let dir = tempdir::Dir::new();
    let file = dir.path.join("agent.json");
    bridge.publish(&file).unwrap();
    let endpoint = Endpoint::read(&file).unwrap();
    assert_eq!(&endpoint, bridge.endpoint());
    let handle = std::thread::spawn(move || {
        let mut session = Session::blank_seeded(1);
        loop {
            match bridge.try_next() {
                Some(request) if request.id == "test.quit" => {
                    request.respond(Ok(Value::Null));
                    break;
                }
                Some(request) => {
                    let result = session
                        .run(&request.id, &request.args)
                        .map_err(Failure::from);
                    request.respond(result);
                }
                None => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        }
    });
    (endpoint, handle, wakes, dir)
}

mod tempdir {
    use std::path::PathBuf;

    pub struct Dir {
        pub path: PathBuf,
    }

    impl Dir {
        pub fn new() -> Dir {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).unwrap();
            let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            let path = std::env::temp_dir().join(format!("mm-agent-test-{name}"));
            std::fs::create_dir_all(&path).unwrap();
            Dir { path }
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[test]
fn commands_sent_over_the_bridge_run_in_the_window() {
    let (endpoint, handle, wakes, dir) = window();
    let mut server = Server::attached(RemoteHost::connect(&endpoint).unwrap());

    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "file.new"}, {"id": "doc.outline"}]}),
    );
    assert!(!failed, "{report}");
    assert_eq!(report["results"][1]["result"][0]["depth"], 0);
    assert!(
        wakes.load(Ordering::SeqCst) >= 2,
        "每条请求都要叫醒界面线程"
    );

    // 窗口那边的拒绝原样传回来。
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "没有这条命令"}]}),
    );
    assert!(failed);
    assert_eq!(report["results"][0]["error"]["code"], "unknown-command");

    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
    assert!(
        !dir.path.join("agent.json").exists(),
        "窗口关闭后连接文件要删掉"
    );
}

#[test]
fn the_bridge_refuses_a_wrong_token() {
    let (endpoint, handle, _, _dir) = window();
    let mut intruder = RemoteHost::connect(&Endpoint {
        port: endpoint.port,
        token: "0".repeat(64),
    })
    .unwrap();
    let error = intruder.run("doc.outline", &Args::new()).unwrap_err();
    assert_eq!(error.code, "unauthorized");

    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
}

#[cfg(unix)]
#[test]
fn the_endpoint_file_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let (endpoint, handle, _, dir) = window();
    let mode = std::fs::metadata(dir.path.join("agent.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
}
