//! 连到正在运行的窗口的通道。
//!
//! 窗口启动时在本机回环地址上开一个端口，把端口号和一个随机口令写进只有当前用户
//! 能读的文件。`mm mcp --attach` 读这个文件连过来，之后 Agent 的每条命令都交给
//! 窗口的界面线程执行：和用户点菜单走的是同一条路，能撤销，改动立刻显示。
//!
//! 只听 127.0.0.1，不接受别的机器；每条请求都要带口令。

use crate::{Failure, Host};
use mm_session::Args;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// 一条请求最长多少字节。
const MAX_LINE: u64 = 16 * 1024 * 1024;
/// 同时最多几个连接。
const MAX_CONNECTIONS: usize = 16;
/// 界面线程多久不回应就算超时（例如窗口正卡在系统对话框上）。
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);

/// 怎样连到窗口。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
}

impl Endpoint {
    /// 从窗口写下的文件读出来。
    pub fn read(path: &Path) -> Result<Endpoint, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|_| "没有找到正在运行的窗口：请先打开导图软件".to_string())?;
        let value: Value =
            serde_json::from_str(&text).map_err(|e| format!("{} 内容不对：{e}", path.display()))?;
        let port = value
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok());
        let token = value.get("token").and_then(Value::as_str);
        match (port, token) {
            (Some(port), Some(token)) => Ok(Endpoint {
                port,
                token: token.to_string(),
            }),
            _ => Err(format!("{} 内容不对", path.display())),
        }
    }
}

/// 窗口把连接方式写在哪个文件里。找不到用户目录时返回 `None`。
pub fn endpoint_file() -> Option<PathBuf> {
    let dir = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        match std::env::var_os("XDG_STATE_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
        }
    };
    Some(dir.join("mindmap-rs").join("agent.json"))
}

/// Agent 发来的一条命令，等界面线程执行。
pub struct Request {
    pub id: String,
    pub args: Args,
    reply: Sender<Result<Value, Failure>>,
}

impl Request {
    /// 把执行结果交还给 Agent。对方已经断开时什么也不做。
    pub fn respond(self, result: Result<Value, Failure>) {
        let _ = self.reply.send(result);
    }
}

/// 窗口这一端。丢弃时删掉写下的连接文件。
pub struct Bridge {
    endpoint: Endpoint,
    requests: Receiver<Request>,
    published: Option<PathBuf>,
}

impl Bridge {
    /// 开始监听。每来一条请求就调用一次 `wake`，让界面线程醒来处理。
    pub fn listen(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Bridge> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(|e| std::io::Error::other(e.to_string()))?;
        let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();

        let (sender, requests) = mpsc::channel();
        let expected = token.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let open = Arc::new(AtomicUsize::new(0));
        std::thread::Builder::new()
            .name("agent-bridge".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                        open.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                    let (sender, expected, wake, counter) =
                        (sender.clone(), expected.clone(), wake.clone(), open.clone());
                    let spawned = std::thread::Builder::new()
                        .name("agent-connection".into())
                        .spawn(move || {
                            let _ = serve(stream, &expected, &sender, wake.as_ref());
                            counter.fetch_sub(1, Ordering::SeqCst);
                        });
                    if spawned.is_err() {
                        // 线程没起来，上面的闭包不会运行，计数在这里还回去。
                        open.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            })?;
        Ok(Bridge {
            endpoint: Endpoint { port, token },
            requests,
            published: None,
        })
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// 把连接方式写进文件，只有当前用户能读。
    pub fn publish(&mut self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = json!({
            "port": self.endpoint.port,
            "token": self.endpoint.token,
            "pid": std::process::id(),
        })
        .to_string();
        // 先删再建，保证权限是新建时给的，而不是沿用旧文件的。
        let _ = std::fs::remove_file(path);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)?.write_all(body.as_bytes())?;
        self.published = Some(path.to_path_buf());
        Ok(())
    }

    /// 取一条等着执行的请求。没有就立刻返回 `None`。
    pub fn try_next(&self) -> Option<Request> {
        self.requests.try_recv().ok()
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(path) = &self.published {
            // 别的窗口可能已经把文件换成了它自己的，只删还是自己写的那份。
            if Endpoint::read(path).is_ok_and(|e| e == self.endpoint) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// 读一行，超过上限或连接结束时返回 `None`。
fn read_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = String::new();
    let read = reader.take(MAX_LINE).read_line(&mut line).ok()?;
    (read > 0 && line.ends_with('\n')).then_some(line)
}

fn same(a: &str, b: &str) -> bool {
    // 比较时间不随内容变化，免得从耗时猜出口令。
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn serve(
    stream: TcpStream,
    token: &str,
    sender: &Sender<Request>,
    wake: &(dyn Fn() + Send + Sync),
) -> std::io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    while let Some(line) = read_line(&mut reader) {
        let result = answer(&line, token, sender, wake);
        let reply = match result {
            Ok(value) => json!({ "ok": true, "result": value }),
            Err(error) => json!({
                "ok": false,
                "error": { "code": error.code, "message": error.message },
            }),
        };
        writeln!(writer, "{reply}")?;
        writer.flush()?;
    }
    Ok(())
}

fn answer(
    line: &str,
    token: &str,
    sender: &Sender<Request>,
    wake: &(dyn Fn() + Send + Sync),
) -> Result<Value, Failure> {
    let message: Value = serde_json::from_str(line)
        .map_err(|e| Failure::new("bad-args", format!("不是有效的 JSON：{e}")))?;
    let given = message
        .get("token")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !same(given, token) {
        return Err(Failure::new("unauthorized", "口令不对"));
    }
    let id = message
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::new("bad-args", "缺少命令 ID"))?;
    let args = match message.get("args") {
        None | Some(Value::Null) => Args::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(Failure::new("bad-args", "args 必须是 JSON 对象")),
    };
    let (reply, result) = mpsc::channel();
    sender
        .send(Request {
            id: id.to_string(),
            args,
            reply,
        })
        .map_err(|_| Failure::new("closed", "窗口已经关闭"))?;
    wake();
    match result.recv_timeout(REPLY_TIMEOUT) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(Failure::new(
            "timeout",
            "窗口没有回应，可能正停在一个对话框上。这条命令之后仍可能被执行",
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(Failure::new("closed", "窗口已经关闭")),
    }
}

/// Agent 这一端：把命令发给窗口执行。
pub struct RemoteHost {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    token: String,
}

impl RemoteHost {
    pub fn connect(endpoint: &Endpoint) -> Result<RemoteHost, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
        let writer = TcpStream::connect_timeout(&address, Duration::from_secs(3))
            .map_err(|_| "连不上窗口：它可能已经关闭，请重新打开导图软件".to_string())?;
        let reader = writer.try_clone().map_err(|e| e.to_string())?;
        Ok(RemoteHost {
            reader: BufReader::new(reader),
            writer,
            token: endpoint.token.clone(),
        })
    }

    /// 连到本机正在运行的窗口。
    pub fn connect_running() -> Result<RemoteHost, String> {
        let path = endpoint_file().ok_or("找不到用户目录")?;
        RemoteHost::connect(&Endpoint::read(&path)?)
    }
}

impl Host for RemoteHost {
    fn run(&mut self, id: &str, args: &Args) -> Result<Value, Failure> {
        let closed = || Failure::new("closed", "和窗口的连接断了");
        let request = json!({ "token": self.token, "id": id, "args": args });
        writeln!(self.writer, "{request}").map_err(|_| closed())?;
        self.writer.flush().map_err(|_| closed())?;
        let mut line = String::new();
        let read = self.reader.read_line(&mut line).map_err(|_| closed())?;
        if read == 0 {
            return Err(closed());
        }
        let reply: Value = serde_json::from_str(&line).map_err(|_| closed())?;
        if reply.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(reply.get("result").cloned().unwrap_or(Value::Null));
        }
        let field = |name: &str| {
            reply
                .get("error")
                .and_then(|e| e.get(name))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        Err(Failure {
            code: field("code"),
            message: field("message"),
        })
    }
}
