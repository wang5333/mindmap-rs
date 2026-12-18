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
