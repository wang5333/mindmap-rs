#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_session::{Access, CommandError, Session, commands};
use serde_json::{Value, json};
use std::path::PathBuf;

mod account_help_ext;
mod advanced_style;
mod ai_account_ext;
mod ai_ops_ext;
mod alignment;
mod app_ext;
mod boundary;
mod clipboard;
mod cloud_ai_ext;
mod cloud_ext;
mod element_style;
mod elements;
mod export_edit_ext;
mod file_ops;
mod find_replace;
mod gantt;
mod import_ext;
mod link_image;
mod map_format;
mod media_elements;
mod prefs_ext;
mod print_ext;
mod relationship;
mod resources;
mod rich_elements;
mod share_ext;
mod sheet_fields;
mod structure;
mod structure_ext;
mod style;
mod task;
mod theme_ext;
mod tools_ext;
mod topic_edit;
mod transfer;
mod view_select_ext;
mod window_pref_ext;
mod zone;

fn run(session: &mut Session, id: &str, args: Value) -> Result<Value, CommandError> {
    let Value::Object(map) = args else {
        panic!("参数必须是 JSON 对象")
    };
    session.run(id, &map)
}

fn ok(session: &mut Session, id: &str, args: Value) -> Value {
    run(session, id, args).unwrap_or_else(|e| panic!("{id} 失败：{e}"))
}

/// 按标题找主题，要求整份文档里只有一个。
fn id(session: &mut Session, title: &str) -> String {
    let hits = ok(session, "doc.search", json!({ "text": title }));
    let exact: Vec<&Value> = hits
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["title"] == title)
        .collect();
    assert_eq!(exact.len(), 1, "标题「{title}」应只有一个");
    exact[0]["id"].as_str().unwrap().to_string()
}

fn root(session: &mut Session, sheet: usize) -> String {
    ok(session, "doc.stats", json!({}))["sheets"][sheet]["rootTopic"]
        .as_str()
        .unwrap()
        .to_string()
}

fn add(session: &mut Session, parent: &str, title: &str) -> String {
    ok(
        session,
        "topic.addChild",
        json!({ "parent": parent, "title": title }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// 把一张画布画成缩进文本，方便整体比较。
fn tree(session: &mut Session, sheet: usize) -> String {
    ok(session, "doc.outline", json!({ "sheet": sheet }))
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            format!(
                "{}{}",
                "  ".repeat(row["depth"].as_u64().unwrap() as usize),
                row["title"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 主题的一个普通字段（会写进文件、本软件按原样保留的那些）。
fn field(session: &Session, topic: &str, key: &str) -> Option<Value> {
    let doc = session.doc();
    doc.topic(doc.find(topic)?)?.extra.get(key).cloned()
}

/// 用手写的 content.json 打开一份文档。包用不压缩的 zip 写成，测试不需要额外依赖。
fn from_content(content: &str) -> Session {
    let entries: [(&str, &[u8]); 3] = [
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#,
        ),
    ];
    Session::from_bytes(stored_zip(&entries)).unwrap()
}

/// 只有一张画布、根主题由参数给出的文档。
fn from_root(root_topic: &str) -> Session {
    from_content(&format!(
        r#"[{{"id":"s","class":"sheet","title":"画布","rootTopic":{root_topic}}}]"#
    ))
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let (crc, size, name_len) = (crc32(data), data.len() as u32, name.len() as u16);
        let common = |buf: &mut Vec<u8>| {
            for v in [20u16, 0, 0, 0, 33] {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            for v in [crc, size, size] {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            buf.extend_from_slice(&name_len.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central);
        for v in [0u16, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let (cd_offset, cd_size, count) =
        (out.len() as u32, central.len() as u32, entries.len() as u16);
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn sheet_field(session: &Session, sheet: usize, key: &str) -> Option<Value> {
    session.doc().sheets().get(sheet)?.extra.get(key).cloned()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mm-session-{}-{name}", std::process::id()));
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

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic")
        .join(name)
}

/// docs/roundtrip.md 的样本 01：两张画布，合计 12 个主题。
fn launch_plan() -> Session {
    let mut s = Session::blank_seeded(7);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "发布会" }),
    );
    ok(
        &mut s,
        "sheet.rename",
        json!({ "sheet": 0, "title": "筹备" }),
    );
    let content = add(&mut s, &r, "内容");
    let script = add(&mut s, &content, "讲稿");
    add(&mut s, &script, "第二版");
    add(&mut s, &content, "演示");
    let venue = add(&mut s, &r, "场地");
    add(&mut s, &venue, "投影");
    add(&mut s, &r, "确认");

    let duty = ok(&mut s, "sheet.add", json!({ "title": "值班" }));
    let r2 = duty["rootTopic"].as_str().unwrap().to_string();
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r2, "title": "现场值班" }),
    );
    for title in ["上午", "下午", "确认"] {
        add(&mut s, &r2, title);
    }
    s
}

const PLAN_SHEET_1: &str =
    "发布会\n  内容\n    讲稿\n      第二版\n    演示\n  场地\n    投影\n  确认";

#[test]
fn building_a_map_from_the_keyboard_commands() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let first = add(&mut s, &r, "一");
    // Enter：在后面加同级；带 before 时加在前面。
    ok(
        &mut s,
        "topic.addSibling",
        json!({ "topic": first, "title": "二" }),
    );
    ok(
        &mut s,
        "topic.addSibling",
        json!({ "topic": first, "title": "零", "before": true }),
    );
    // Tab：加子主题，默认排在最后；index 可以指定位置。
    add(&mut s, &first, "一.2");
    ok(
        &mut s,
        "topic.addChild",
        json!({ "parent": first, "title": "一.1", "index": 0 }),
    );

    assert_eq!(
        tree(&mut s, 0),
        "中心主题\n  零\n  一\n    一.1\n    一.2\n  二"
    );
    assert!(matches!(
        run(&mut s, "topic.addSibling", json!({ "topic": r })),
        Err(CommandError::BadArgs(_))
    ));
}

/// 不给标题时按原版起默认标题（docs/observed/01 第二节）；明确给空字符串仍然留空，
/// 否则调用方没有办法建一个空标题的主题。
#[test]
fn a_topic_added_without_a_title_gets_the_default_one() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let first = ok(&mut s, "topic.addChild", json!({ "parent": r }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(&mut s, "topic.addSibling", json!({ "topic": first }));
    ok(
        &mut s,
        "topic.addSibling",
        json!({ "topic": first, "before": true }),
    );
    ok(&mut s, "topic.addChild", json!({ "parent": first }));
    ok(
        &mut s,
        "topic.addChild",
        json!({ "parent": first, "title": "" }),
    );
    assert_eq!(
        tree(&mut s, 0),
        "中心主题\n  分支主题 3\n  分支主题 1\n    细分主题 1\n    \n  分支主题 2"
    );

    // 默认标题是命令的一部分，撤销一步就连主题一起没了。
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        tree(&mut s, 0),
        "中心主题\n  分支主题 3\n  分支主题 1\n  分支主题 2"
    );
}

#[test]
fn launch_plan_survives_edit_move_undo_redo_and_two_saves() {
    let dir = TempDir::new("plan");
    let mut s = launch_plan();
    assert_eq!(ok(&mut s, "doc.stats", json!({}))["topics"], 12);
    assert_eq!(tree(&mut s, 0), PLAN_SHEET_1);
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("01.xmind") }),
    );

    // 另一端打开，改标题（中文、符号、表情混排）。
    let mut s = Session::open(dir.path("01.xmind").as_ref()).unwrap();
    assert_eq!(s.access(), &Access::Editable);
    let v2 = id(&mut s, "第二版");
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": v2, "title": "第三版 · 上海 🧭" }),
    );
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["topics"],
        12,
        "改标题不新增主题"
    );

    // 把「讲稿」连同子树移到「场地」下，放在「投影」之后。
    let (script, venue, projector) = (id(&mut s, "讲稿"), id(&mut s, "场地"), id(&mut s, "投影"));
    ok(
        &mut s,
        "topic.move",
        json!({ "topic": script, "parent": venue, "after": projector }),
    );
    let moved =
        "发布会\n  内容\n    演示\n  场地\n    投影\n    讲稿\n      第三版 · 上海 🧭\n  确认";
    assert_eq!(tree(&mut s, 0), moved);
    assert_eq!(id(&mut s, "讲稿"), script, "移动后 ID 不变");

    // 撤销只还原移动，标题仍是新的；重做后位置正确。
    assert_eq!(ok(&mut s, "edit.undo", json!({}))["undone"], "移动主题");
    assert_eq!(
        tree(&mut s, 0),
        PLAN_SHEET_1.replace("第二版", "第三版 · 上海 🧭")
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(tree(&mut s, 0), moved);

    // 两张画布各有一个「确认」，只改第二张里的那个。
    let confirm = ok(&mut s, "doc.outline", json!({ "sheet": 1 }))[3]["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": confirm, "title": "已确认" }),
    );
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("02.xmind") }),
    );

    let mut s = Session::open(dir.path("02.xmind").as_ref()).unwrap();
    assert_eq!(tree(&mut s, 0), moved);
    assert_eq!(tree(&mut s, 1), "现场值班\n  上午\n  下午\n  已确认");
    assert_eq!(ok(&mut s, "doc.stats", json!({}))["topics"], 12);
    let sheets = ok(&mut s, "doc.stats", json!({}));
    assert_eq!(sheets["sheets"][0]["title"], "筹备");
    assert_eq!(sheets["sheets"][1]["title"], "值班");
}

#[test]
fn refused_command_changes_nothing_and_adds_no_history() {
    let mut s = launch_plan();
    let before = tree(&mut s, 0);
    let (content, script) = (id(&mut s, "内容"), id(&mut s, "讲稿"));
    let depth = {
        let mut n = 0;
        while s.can_undo() {
            ok(&mut s, "edit.undo", json!({}));
            n += 1;
        }
        for _ in 0..n {
            ok(&mut s, "edit.redo", json!({}));
        }
        n
    };

    let refused = run(
        &mut s,
        "topic.move",
        json!({ "topic": content, "parent": script }),
    );
    assert_eq!(refused.unwrap_err().code(), "refused");
    let central = root(&mut s, 0);
    assert_eq!(
        run(&mut s, "topic.delete", json!({ "topic": central }))
            .unwrap_err()
            .code(),
        "refused"
    );
    assert_eq!(tree(&mut s, 0), before);

    let mut undone = 0;
    while s.can_undo() {
        ok(&mut s, "edit.undo", json!({}));
        undone += 1;
    }
    assert_eq!(undone, depth, "被拒绝的命令不进入撤销历史");
}

#[test]
fn delete_and_fold_are_undone_as_whole_commands() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    assert_eq!(
        ok(&mut s, "topic.delete", json!({ "topic": content }))["removed"],
        4
    );
    assert_eq!(tree(&mut s, 0), "发布会\n  场地\n    投影\n  确认");
    assert!(matches!(
        run(&mut s, "topic.get", json!({ "topic": content })),
        Err(CommandError::BadArgs(_))
    ));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), PLAN_SHEET_1);

    // 不填 folded 时切换；往折叠的主题里加子主题会展开它，一次撤销同时还原两件事。
    assert_eq!(
        ok(&mut s, "topic.setFolded", json!({ "topic": content }))["folded"],
        true
    );
    add(&mut s, &content, "新增");
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": content }))["folded"],
        false
    );
    ok(&mut s, "edit.undo", json!({}));
    let info = ok(&mut s, "topic.get", json!({ "topic": content }));
    assert_eq!(info["folded"], true);
    assert_eq!(info["children"].as_array().unwrap().len(), 2);
}

#[test]
fn move_accepts_before_after_index_and_defaults_to_the_end() {
    let mut s = Session::blank_seeded(3);
    let r = root(&mut s, 0);
    let ids: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|t| add(&mut s, &r, t))
        .collect();
    let order = |s: &mut Session| {
        tree(s, 0)
            .replace("中心主题\n", "")
            .replace(['\n', ' '], "")
    };

    ok(
        &mut s,
        "topic.move",
        json!({ "topic": ids[0], "parent": r, "after": ids[2] }),
    );
    assert_eq!(order(&mut s), "bcad");
    ok(
        &mut s,
        "topic.move",
        json!({ "topic": ids[3], "parent": r, "before": ids[1] }),
    );
    assert_eq!(order(&mut s), "dbca");
    ok(
        &mut s,
        "topic.move",
        json!({ "topic": ids[3], "parent": r }),
    );
    assert_eq!(order(&mut s), "bcad");
    ok(
        &mut s,
        "topic.move",
        json!({ "topic": ids[3], "parent": r, "index": 0 }),
    );
    assert_eq!(order(&mut s), "dbca");

    for bad in [
        json!({ "topic": ids[0], "parent": r, "before": ids[1], "index": 0 }),
        json!({ "topic": ids[0], "parent": r, "before": ids[0] }),
        json!({ "topic": ids[0], "parent": ids[1], "after": ids[2] }),
    ] {
        assert!(matches!(
            run(&mut s, "topic.move", bad),
            Err(CommandError::BadArgs(_))
        ));
    }
    assert_eq!(order(&mut s), "dbca");
}

#[test]
fn sheets_can_be_added_renamed_removed_and_undone() {
    let mut s = Session::blank_seeded(4);
    let second = ok(&mut s, "sheet.add", json!({}));
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["sheets"][1]["title"],
        "画布 2"
    );
    ok(
        &mut s,
        "sheet.rename",
        json!({ "sheet": second["id"], "title": "值班" }),
    );
    ok(&mut s, "sheet.remove", json!({ "sheet": 0 }));
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["sheets"][0]["title"],
        "值班"
    );
    assert_eq!(
        run(&mut s, "sheet.remove", json!({ "sheet": 0 }))
            .unwrap_err()
            .code(),
        "refused",
        "最后一张画布不能删"
    );
    ok(&mut s, "edit.undo", json!({}));
    let stats = ok(&mut s, "doc.stats", json!({}));
    assert_eq!(stats["sheets"].as_array().unwrap().len(), 2);
    assert_eq!(stats["sheets"][0]["title"], "画布 1");
}

#[test]
fn arguments_are_validated_before_anything_runs() {
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    for (command, args) in [
        ("topic.setTitle", json!({ "topic": r })),
        ("topic.setTitle", json!({ "topic": r, "title": 5 })),
        (
            "topic.setTitle",
            json!({ "topic": r, "title": "x", "extra": 1 }),
        ),
        ("topic.setTitle", json!({ "topic": "不存在", "title": "x" })),
        ("topic.addChild", json!({ "parent": r, "index": -1 })),
        ("doc.outline", json!({ "sheet": 9 })),
    ] {
        let error = run(&mut s, command, args.clone()).unwrap_err();
        assert_eq!(error.code(), "bad-args", "{command} {args}");
    }
    assert_eq!(
        run(&mut s, "topic.fly", json!({})).unwrap_err().code(),
        "unknown-command"
    );
    assert!(!s.is_dirty());
}

#[test]
fn unchanged_file_is_saved_byte_for_byte_even_after_edit_and_undo() {
    let dir = TempDir::new("verbatim");
    let source = fixture("unknown-fields.xmind");
    let original = std::fs::read(&source).unwrap();
    let mut s = Session::open(&source).unwrap();

    let c = id(&mut s, "投影");
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": c, "title": "临时改一下" }),
    );
    assert!(s.is_dirty());
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty(), "撤销回原状后不算有修改");

    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("copy.xmind") }),
    );
    assert_eq!(std::fs::read(dir.path("copy.xmind")).unwrap(), original);
}

#[test]
fn read_only_file_refuses_edits_but_can_be_copied() {
    let dir = TempDir::new("readonly");
    let source = fixture("legacy-xml-only.xmind");
    let mut s = Session::open(&source).unwrap();
    assert!(matches!(s.access(), Access::ReadOnly(_)));
    assert_eq!(ok(&mut s, "doc.stats", json!({}))["readable"], false);

    assert_eq!(
        run(&mut s, "sheet.add", json!({})).unwrap_err().code(),
        "read-only"
    );
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("copy.xmind") }),
    );
    assert_eq!(
        std::fs::read(dir.path("copy.xmind")).unwrap(),
        std::fs::read(&source).unwrap()
    );
}

#[test]
fn protected_structures_are_refused_with_an_explanation() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let notices = ok(&mut s, "doc.stats", json!({}))["notices"].to_string();
    for code in ["pinned", "order-locked", "aux-topics"] {
        assert!(notices.contains(code), "打开时应提示 {code}");
    }

    let venue = id(&mut s, "场地");
    let refused = run(
        &mut s,
        "topic.addChild",
        json!({ "parent": venue, "title": "灯光" }),
    );
    assert!(refused.unwrap_err().to_string().contains("概要"));

    let demo = id(&mut s, "演示");
    let refused = run(&mut s, "topic.delete", json!({ "topic": demo }));
    assert!(refused.unwrap_err().to_string().contains("关系线"));
    assert!(!s.is_dirty());

    let info = ok(&mut s, "topic.get", json!({ "topic": demo }));
    assert_eq!(info["referenced"], true);
    assert_eq!(info["preservedFields"], json!(["image"]));
}

#[test]
fn save_detects_a_file_changed_behind_our_back() {
    let dir = TempDir::new("conflict");
    let path = dir.path("shared.xmind");
    let mut s = launch_plan();
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    assert_eq!(
        ok(&mut s, "file.save", json!({}))["written"],
        false,
        "没有改动时不重写"
    );

    // 另一个程序改了同一个文件。
    let mut other = Session::open(path.as_ref()).unwrap();
    let confirm = ok(&mut other, "doc.outline", json!({ "sheet": 1 }))[3]["id"].clone();
    ok(
        &mut other,
        "topic.setTitle",
        json!({ "topic": confirm, "title": "对方的修改" }),
    );
    ok(&mut other, "file.save", json!({}));
    let theirs = std::fs::read(&path).unwrap();

    let venue = id(&mut s, "场地");
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": venue, "title": "我的修改" }),
    );
    assert_eq!(
        run(&mut s, "file.save", json!({})).unwrap_err().code(),
        "conflict"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        theirs,
        "对方的版本没有被覆盖"
    );
    assert!(s.is_dirty(), "我的修改还在，可以另存");

    assert_eq!(
        run(&mut s, "file.saveAs", json!({ "path": path }))
            .unwrap_err()
            .code(),
        "conflict"
    );
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("mine.xmind") }),
    );
    assert!(!s.is_dirty());
}

#[test]
fn save_as_does_not_overwrite_another_file_unless_told_to() {
    let dir = TempDir::new("overwrite");
    let path = dir.path("exists.xmind");
    std::fs::write(&path, b"someone else's file").unwrap();
    let mut s = launch_plan();

    assert_eq!(
        run(&mut s, "file.saveAs", json!({ "path": path }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"someone else's file");
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": path, "overwrite": true }),
    );
    assert_eq!(Session::open(path.as_ref()).unwrap().doc().live_count(), 12);
    let leftovers: Vec<_> = std::fs::read_dir(&dir.0).unwrap().collect();
    assert_eq!(leftovers.len(), 1, "保存后不留临时文件");
}

#[test]
fn save_dirty_tabs_saves_every_dirty_page_with_a_path() {
    let dir = TempDir::new("save-dirty-tabs");
    let a_path = dir.path("a.xmind");
    let b_path = dir.path("b.xmind");

    let mut a = Session::blank_seeded(1);
    let a_root = root(&mut a, 0);
    ok(
        &mut a,
        "topic.setTitle",
        json!({ "topic": a_root, "title": "甲根" }),
    );
    add(&mut a, &a_root, "待剪切");
    ok(&mut a, "file.saveAs", json!({ "path": a_path }));
    let mut b = Session::blank_seeded(2);
    let b_root = root(&mut b, 0);
    ok(
        &mut b,
        "topic.setTitle",
        json!({ "topic": b_root, "title": "乙根" }),
    );
    ok(&mut b, "file.saveAs", json!({ "path": b_path }));

    let mut s = Session::open(std::path::Path::new(&a_path)).unwrap();
    let cut = id(&mut s, "待剪切");
    ok(&mut s, "edit.cut", json!({ "topic": cut }));
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.open", json!({ "path": b_path }));
    let b_root = root(&mut s, 0);
    ok(&mut s, "edit.paste", json!({ "topic": b_root }));
    ok(&mut s, "window.prevTab", json!({}));
    assert_eq!(s.tabs().filter(|tab| tab.is_dirty()).count(), 2);

    let saved = s.save_dirty_tabs().unwrap();
    assert_eq!(
        saved.iter().map(|tab| tab.index).collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(saved.iter().all(|tab| tab.written));
    assert!(s.tabs().all(|tab| !tab.is_dirty()), "两页都存好了");

    let mut reopened = Session::open(std::path::Path::new(&b_path)).unwrap();
    assert_eq!(tree(&mut reopened, 0), "乙根\n  待剪切");
    let mut reopened_a = Session::open(std::path::Path::new(&a_path)).unwrap();
    assert_eq!(tree(&mut reopened_a, 0), "甲根");
}

#[test]
fn save_dirty_tabs_refuses_a_dirty_page_without_a_path() {
    let dir = TempDir::new("save-dirty-untitled");
    let a_path = dir.path("a.xmind");
    let mut a = Session::blank_seeded(3);
    let a_root = root(&mut a, 0);
    add(&mut a, &a_root, "甲");
    ok(&mut a, "file.saveAs", json!({ "path": a_path }));
    let before = std::fs::read(&a_path).unwrap();

    let mut s = Session::open(std::path::Path::new(&a_path)).unwrap();
    let a_root = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": a_root, "title": "甲改" }),
    );
    ok(&mut s, "file.newTab", json!({}));
    let new_root = root(&mut s, 0);
    add(&mut s, &new_root, "未命名页的改动");

    let error = s.save_dirty_tabs().unwrap_err();
    let message = error.to_string();
    assert!(message.contains("第 2 个标签页"), "{message}");
    assert!(message.contains("没有保存位置"), "{message}");
    assert!(s.is_dirty(), "拒绝后修改还在");
    assert_eq!(std::fs::read(&a_path).unwrap(), before, "没有只保存一部分");

    let b_path = dir.path("b.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": b_path }));
    add(&mut s, &new_root, "未命名页的改动 2");
    let saved = s.save_dirty_tabs().unwrap();
    assert_eq!(saved.len(), 2);
    assert!(s.tabs().all(|tab| !tab.is_dirty()));
}

#[test]
fn new_and_open_ask_before_dropping_unsaved_changes() {
    let dir = TempDir::new("unsaved");
    let mut s = launch_plan();
    assert_eq!(
        run(&mut s, "file.new", json!({})).unwrap_err().code(),
        "unsaved"
    );
    let source = fixture("plan-7-sheets.xmind").display().to_string();
    assert_eq!(
        run(&mut s, "file.open", json!({ "path": source }))
            .unwrap_err()
            .code(),
        "unsaved"
    );
    assert_eq!(tree(&mut s, 0), PLAN_SHEET_1);

    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("saved.xmind") }),
    );
    let opened = ok(&mut s, "file.open", json!({ "path": source }));
    assert_eq!(opened["sheets"].as_array().unwrap().len(), 7);

    let central = root(&mut s, 0);
    add(&mut s, &central, "改动");
    let fresh = ok(&mut s, "file.new", json!({ "discardChanges": true }));
    assert_eq!(fresh["topics"], 1);
    assert_eq!(fresh["path"], Value::Null);
}

#[test]
fn svg_export_draws_every_visible_topic() {
    let dir = TempDir::new("svg");
    let mut s = launch_plan();
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("plan.xmind") }),
    );
    let path = dir.path("plan.svg");
    let result = ok(&mut s, "file.export.svg", json!({ "path": path }));
    assert_eq!(result["topics"], 8);
    assert_eq!(result["unsupportedStructure"], Value::Null);
    assert_eq!(result["skippedRelationships"], 0);
    assert_eq!(result["skippedRelationshipTitles"], 0);

    let image = std::fs::read_to_string(&path).unwrap();
    assert!(image.starts_with("<svg"));
    assert!(image.contains("发布会") && image.contains("第二版"));
    assert_eq!(
        run(&mut s, "file.export.svg", json!({ "path": path }))
            .unwrap_err()
            .code(),
        "bad-args",
        "不悄悄覆盖已有文件"
    );
    assert!(!s.is_dirty(), "导出不算修改文档");
}

#[test]
fn search_is_case_insensitive_and_spans_sheets() {
    let mut s = launch_plan();
    let hits = ok(&mut s, "doc.search", json!({ "text": "确认" }));
    assert_eq!(hits.as_array().unwrap().len(), 2);
    assert_ne!(hits[0]["sheet"], hits[1]["sheet"]);

    let r = root(&mut s, 0);
    add(&mut s, &r, "Roadmap Q3");
    assert_eq!(
        ok(&mut s, "doc.search", json!({ "text": "roadmap" }))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ok(&mut s, "doc.search", json!({ "text": "", "limit": 3 }))
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn every_command_describes_itself() {
    let mut seen = std::collections::HashSet::new();
    for command in commands::registry() {
        assert!(seen.insert(command.id), "命令 ID 重复：{}", command.id);
        let about = command.describe();
        assert_eq!(about["id"], command.id);
        assert!(!command.title.is_empty());
        for param in about["params"].as_array().unwrap() {
            assert!(!param["doc"].as_str().unwrap().is_empty());
        }
    }
}

#[test]
fn every_edit_command_is_refused_on_a_read_only_file() {
    let mut s = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for command in commands::registry() {
        let about = command.describe();
        if about["effect"] != "edit" {
            continue;
        }
        let mut args = serde_json::Map::new();
        for param in about["params"].as_array().unwrap() {
            if param["required"] == true {
                let dummy = match param["kind"].as_str().unwrap() {
                    "bool" => json!(true),
                    "number" => json!(-44.5),
                    "index" | "sheet" => json!(1),
                    _ => json!("x"),
                };
                args.insert(param["name"].as_str().unwrap().into(), dummy);
            }
        }
        let error = s.run(command.id, &args).unwrap_err();
        assert_eq!(error.code(), "read-only", "{}", command.id);
    }
    assert!(!s.is_dirty());
}

#[test]
fn central_target_is_resolved_by_sheet_id_without_an_edit() {
    let mut s = launch_plan();
    let id = s.doc().sheets()[1].id.clone();
    let before = s.doc().revision();
    let result = ok(&mut s, "edit.goToCentral", json!({"sheet":id}));
    assert_eq!(result["sheetIndex"], 1);
    assert_eq!(result["rootTopic"], root(&mut s, 1));
    assert!(run(&mut s, "edit.goToCentral", json!({"sheet":7})).is_err());
    assert_eq!(s.doc().revision(), before);
}

#[test]
fn sheet_prev_respects_the_edge_and_sheet_ids() {
    let mut s = launch_plan();
    let before = s.doc().revision();
    let id = s.doc().sheets()[1].id.clone();
    let target = ok(&mut s, "sheet.prev", json!({"sheet":id}));
    assert_eq!(
        target,
        json!({"sheet":s.doc().sheets()[0].id,"sheetIndex":0,"moved":true})
    );
    let edge = ok(&mut s, "sheet.prev", json!({"sheet":0}));
    assert_eq!(edge["sheetIndex"], 0);
    assert_eq!(edge["moved"], false);
    assert!(run(&mut s, "sheet.prev", json!({"sheet":"missing"})).is_err());
    assert_eq!(s.doc().revision(), before);
}

#[test]
fn sheet_next_respects_the_edge_and_sheet_ids() {
    let mut s = launch_plan();
    let before = s.doc().revision();
    let id = s.doc().sheets()[0].id.clone();
    let target = ok(&mut s, "sheet.next", json!({"sheet":id}));
    assert_eq!(
        target,
        json!({"sheet":s.doc().sheets()[1].id,"sheetIndex":1,"moved":true})
    );
    let edge = ok(&mut s, "sheet.next", json!({"sheet":1}));
    assert_eq!(edge["sheetIndex"], 1);
    assert_eq!(edge["moved"], false);
    assert!(run(&mut s, "sheet.next", json!({"sheet":"missing"})).is_err());
    assert_eq!(s.doc().revision(), before);
}

#[test]
fn zoom_in_caps_without_editing() {
    let mut s = Session::blank();
    assert_eq!(ok(&mut s, "view.zoomIn", json!({}))["zoom"], 1.2);
    for _ in 0..12 {
        ok(&mut s, "view.zoomIn", json!({}));
    }
    assert_eq!(ok(&mut s, "doc.stats", json!({}))["zoom"], 4.0);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn zoom_out_reverses_zoom_in_and_stops_at_ten_percent() {
    let mut s = Session::blank();
    ok(&mut s, "view.zoomIn", json!({}));
    assert_eq!(ok(&mut s, "view.zoomOut", json!({}))["zoom"], 1.0);
    for _ in 0..20 {
        ok(&mut s, "view.zoomOut", json!({}));
    }
    assert_eq!(ok(&mut s, "doc.stats", json!({}))["zoom"], 0.1);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn zoom_percent_rejects_out_of_range_without_changing_scale() {
    let mut s = Session::blank();
    ok(&mut s, "view.zoomScale", json!({"percent":137}));
    for value in [json!(9), json!(401), json!(100.5)] {
        assert!(run(&mut s, "view.zoomScale", json!({"percent":value})).is_err());
    }
    assert_eq!(ok(&mut s, "doc.stats", json!({}))["zoom"], 1.37);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn fit_map_limits_both_axes_and_preserves_history() {
    let mut s = Session::blank();
    for (w, h, expected) in [
        (1440, 400, 0.5),
        (300, 260, 2.0),
        (10000, 10000, 0.1),
        (100, 100, 4.0),
    ] {
        let v = ok(
            &mut s,
            "view.fitMap",
            json!({"width":800,"height":600,"contentWidth":w,"contentHeight":h}),
        );
        assert_eq!(v["zoom"], expected);
    }
    assert!(!s.can_undo() && !s.is_dirty());
    let r = root(&mut s, 0);
    add(&mut s, &r, "待撤销");
    let v = ok(&mut s, "view.fitMap", json!({"width":7680,"height":4320}));
    assert_eq!(v["zoom"], 4.0);
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
}

#[test]
fn fit_map_refuses_invalid_geometry_without_rescaling() {
    let mut s = Session::blank();
    ok(&mut s, "view.zoomScale", json!({"percent":137}));
    for args in [
        json!({}),
        json!({"width":0,"height":600}),
        json!({"width":800,"height":80}),
        json!({"width":800,"height":600,"contentWidth":400}),
        json!({"width":800,"height":600,"contentWidth":400,"contentHeight":0}),
        json!({"width":800,"height":600,"sheet":1}),
    ] {
        assert!(run(&mut s, "view.fitMap", args).is_err());
        assert_eq!(ok(&mut s, "doc.stats", json!({}))["zoom"], 1.37);
    }
    assert!(!s.can_undo() && !s.is_dirty());
}

#[test]
fn actual_size_does_not_consume_history() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "待撤销");
    ok(&mut s, "view.zoomScale", json!({"percent":314}));
    assert_eq!(ok(&mut s, "view.actualSize", json!({}))["zoom"], 1.0);
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
}

#[test]
fn toggle_sheet_bar_without_editing() {
    let mut s = Session::blank();
    ok(&mut s, "view.sheetBar", json!({"enabled":false}));
    assert!(!s.view().sheet_bar);
    ok(&mut s, "view.sheetBar", json!({}));
    assert!(s.view().sheet_bar);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn toggle_status_bar_without_editing() {
    let mut s = Session::blank();
    ok(&mut s, "view.statusBar", json!({"enabled":false}));
    assert!(!s.view().status_bar);
    ok(&mut s, "view.statusBar", json!({}));
    assert!(s.view().status_bar);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn topic_navigation_can_be_explicitly_reopened() {
    let mut s = Session::blank();
    for _ in 0..2 {
        ok(&mut s, "view.navPanel.topic", json!({"enabled":true}));
    }
    assert_eq!(s.view().navigation, Some("topic"));
    ok(&mut s, "view.navPanel.topic", json!({}));
    assert_eq!(s.view().navigation, None);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn note_search_filters_contents_and_switches_panels() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "insert.note",
        json!({"topic":r,"text":"Review 方案"}),
    );
    ok(&mut s, "view.navPanel.topic", json!({}));
    let rev = s.doc().revision();
    let rows = ok(&mut s, "view.navPanel.notes", json!({"text":"VIEW 方"}));
    assert_eq!(rows["items"][0]["topic"], r);
    let empty = ok(
        &mut s,
        "view.navPanel.notes",
        json!({"enabled":true,"text":"别的"}),
    );
    assert_eq!(empty["items"], json!([]));
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn marker_navigation_separates_same_named_label() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "insert.marker",
        json!({"topic":r,"marker":"priority-1"}),
    );
    ok(
        &mut s,
        "insert.label",
        json!({"topic":r,"label":"priority-1"}),
    );
    let rows = ok(&mut s, "view.navPanel.markers", json!({}));
    assert_eq!(rows["items"][0]["kind"], "markers");
    assert_eq!(rows["items"][1]["kind"], "labels");
    assert_eq!(rows["items"][1]["topic"], r);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.tag_rows().len(), 1);
}

#[test]
fn format_panel_is_independent_from_navigation() {
    let mut s = Session::blank();
    ok(&mut s, "view.navPanel.topic", json!({}));
    ok(&mut s, "view.formatPanel.style", json!({"enabled":false}));
    assert_eq!(s.view().format_panel, None);
    assert_eq!(s.view().navigation, Some("topic"));
    ok(&mut s, "view.formatPanel.style", json!({}));
    assert_eq!(s.view().format_panel, Some("style"));
    assert!(!s.is_dirty());
}

#[test]
fn canvas_panel_replaces_style_without_hiding_another_tab() {
    let mut s = Session::blank();
    ok(&mut s, "view.formatPanel.map", json!({}));
    ok(&mut s, "view.formatPanel.style", json!({"enabled":false}));
    assert_eq!(s.view().format_panel, Some("map"));
    ok(&mut s, "view.formatPanel.map", json!({}));
    assert_eq!(s.view().format_panel, None);
    assert!(!s.can_undo());
}

#[test]
fn entering_outline_twice_preserves_mode_and_document() {
    let mut s = Session::blank();
    for _ in 0..2 {
        ok(&mut s, "view.outliner", json!({}));
    }
    assert!(s.view().outliner);
    assert!(!s.can_undo() && !s.is_dirty());
}

#[test]
fn mind_map_restores_scale_after_outline() {
    let mut s = Session::blank();
    ok(&mut s, "view.zoomScale", json!({"percent":150}));
    ok(&mut s, "view.outliner", json!({}));
    assert_eq!(ok(&mut s, "view.mindMap", json!({}))["zoom"], 1.5);
    assert!(!s.view().outliner && !s.is_dirty());
}

#[test]
fn switch_representation_alternates_without_history() {
    let mut s = Session::blank();
    for expected in [true, false, true] {
        assert_eq!(
            ok(&mut s, "view.switchMapOutliner", json!({}))["outliner"],
            expected
        );
        assert_eq!(s.view().outliner, expected);
    }
    assert!(!s.can_undo());
}

#[test]
fn outline_create_inserts_after_anchor_and_respects_order_locks() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = ok(
        &mut s,
        "outline.createTopic",
        json!({"topic":r,"title":"甲"}),
    )["id"]
        .clone();
    add(&mut s, &r, "丙");
    let before = ok(&mut s, "doc.outline", json!({}));
    ok(
        &mut s,
        "outline.createTopic",
        json!({"topic":a,"title":"乙"}),
    );
    assert_eq!(ok(&mut s, "doc.outline", json!({}))[2]["title"], "乙");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(ok(&mut s, "doc.outline", json!({})), before);
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let locked = id(&mut s, "投影");
    assert!(run(&mut s, "outline.createTopic", json!({"topic":locked})).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn outline_delete_restores_whole_branch_and_protects_references() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &a, "子");
    let b = add(&mut s, &r, "乙");
    let before = ok(&mut s, "doc.outline", json!({}));
    let result = ok(&mut s, "outline.quickDelete", json!({"topic":a}));
    assert_eq!(result["removed"], 2);
    assert_eq!(result["next"], b);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(ok(&mut s, "doc.outline", json!({})), before);
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let locked = id(&mut s, "演示");
    assert!(run(&mut s, "outline.quickDelete", json!({"topic":locked})).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn next_peer_skips_descendants_and_stops_at_last_sibling() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &a, "子");
    let b = add(&mut s, &r, "乙");
    let rev = s.doc().revision();
    assert_eq!(
        ok(&mut s, "outline.moveToNextSameLevel", json!({"topic":a}))["topic"],
        b
    );
    assert!(run(&mut s, "outline.moveToNextSameLevel", json!({"topic":b})).is_err());
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn outline_end_counts_unicode_instead_of_bytes() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲🦀");
    let rev = s.doc().revision();
    assert_eq!(
        ok(&mut s, "outline.moveToEnd", json!({"topic":a}))["offset"],
        2
    );
    assert_eq!(
        ok(
            &mut s,
            "outline.moveToEnd",
            json!({"topic":a,"draft":"甲🦀乙"})
        )["offset"],
        3
    );
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn caret_start_resolves_only_existing_titles() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    assert_eq!(
        ok(&mut s, "edit.moveCaretStart", json!({"topic":r}))["offset"],
        0
    );
    assert!(run(&mut s, "edit.moveCaretStart", json!({"topic":"missing"})).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn end_of_multiline_draft_leaves_saved_title_intact() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    assert_eq!(
        ok(
            &mut s,
            "edit.moveCaretEnd",
            json!({"topic":r,"draft":"首\n末🦀"})
        )["offset"],
        4
    );
    assert!(!s.is_dirty());
}

#[test]
fn line_break_replaces_unicode_range_atomically() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲🦀乙");
    assert!(run(&mut s, "edit.lineBreak", json!({"topic":a,"start":4})).is_err());
    ok(
        &mut s,
        "edit.lineBreak",
        json!({"topic":a,"start":1,"end":2}),
    );
    assert_eq!(
        ok(&mut s, "topic.get", json!({"topic":a}))["title"],
        "甲\n乙"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({"topic":a}))["title"],
        "甲🦀乙"
    );
}

#[test]
fn all_topics_preserves_order_skips_other_sheets_and_includes_hidden() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &a, "乙");
    ok(&mut s, "topic.setFolded", json!({"topic":a,"folded":true}));
    ok(&mut s, "sheet.add", json!({}));
    let rev = s.doc().revision();
    assert_eq!(
        ok(&mut s, "select.all", json!({}))["topics"],
        json!([r, a, b])
    );
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn selection_descendants_distinguishes_branches() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let x = add(&mut s, &a, "甲一");
    add(&mut s, &x, "甲一子");
    let b = add(&mut s, &r, "乙");
    add(&mut s, &b, "乙一");
    let rev = s.doc().revision();
    let result = ok(&mut s, "select.descendants", json!({"topic":a}));
    assert_eq!(result["topics"], json!([x, id(&mut s, "甲一子")]));
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn selection_siblings_distinguishes_branches() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let x = add(&mut s, &a, "甲一");
    add(&mut s, &x, "甲一子");
    let b = add(&mut s, &r, "乙");
    add(&mut s, &b, "乙一");
    let rev = s.doc().revision();
    let result = ok(&mut s, "select.siblings", json!({"topic":a}));
    assert_eq!(result["topics"], json!([a, b]));
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn selection_same_level_distinguishes_branches() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let x = add(&mut s, &a, "甲一");
    add(&mut s, &x, "甲一子");
    let b = add(&mut s, &r, "乙");
    add(&mut s, &b, "乙一");
    let rev = s.doc().revision();
    let result = ok(&mut s, "select.sameLevel", json!({"topic":x}));
    assert_eq!(result["topics"], json!([x, id(&mut s, "乙一")]));
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn floating_selects_detached_topic() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let tid = id(&mut s, "自由主题");
    let val = ok(&mut s, "select.floating", json!({"sheet": 0}));
    assert_eq!(val["topics"], json!([tid]));
    assert_eq!(val["sheetIndex"], json!(0));
}

#[test]
fn floating_empty_on_second_sheet() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let val = ok(&mut s, "select.floating", json!({"sheet": 1}));
    assert_eq!(val["topics"], json!([]));
    assert_eq!(val["sheetIndex"], json!(1));
}

#[test]
fn floating_rejects_invalid_sheet() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let r = run(&mut s, "select.floating", json!({"sheet": 99}));
    assert!(r.is_err());
}

#[test]
fn floating_does_not_dirty_session() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    ok(&mut s, "select.floating", json!({"sheet": 0}));
    assert!(!s.is_dirty());
}

#[test]
fn callouts_selects_callout_topic() {
    let mut s = Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap();
    let tid = id(&mut s, "Callout");
    let val = ok(&mut s, "select.callouts", json!({"sheet": 0}));
    assert_eq!(val["topics"], json!([tid]));
    assert_eq!(val["sheetIndex"], json!(0));
}

#[test]
fn callouts_empty_on_second_sheet() {
    let mut s = Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap();
    let val = ok(&mut s, "select.callouts", json!({"sheet": 1}));
    assert_eq!(val["topics"], json!([]));
    assert_eq!(val["sheetIndex"], json!(1));
}

#[test]
fn callouts_rejects_invalid_sheet() {
    let mut s = Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap();
    let r = run(&mut s, "select.callouts", json!({"sheet": 99}));
    assert!(r.is_err());
}

#[test]
fn callouts_does_not_dirty_session() {
    let mut s = Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap();
    ok(&mut s, "select.callouts", json!({"sheet": 0}));
    assert!(!s.is_dirty());
}

fn summary_sample() -> Session {
    Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    )
    .unwrap()
}

#[test]
fn summaries_selects_summary_topic() {
    let mut s = summary_sample();
    let tid = id(&mut s, "aaa");
    let val = ok(&mut s, "select.summaries", json!({"sheet": 0}));
    assert_eq!(val["topics"], json!([tid]));
    assert_eq!(val["sheetIndex"], json!(0));
}

#[test]
fn summaries_defaults_to_first_sheet() {
    let mut s = summary_sample();
    let tid = id(&mut s, "aaa");
    let val = ok(&mut s, "select.summaries", json!({}));
    assert_eq!(val["topics"], json!([tid]));
    assert_eq!(val["sheetIndex"], json!(0));
}

#[test]
fn summaries_does_not_dirty_session() {
    let mut s = summary_sample();
    ok(&mut s, "select.summaries", json!({"sheet": 0}));
    assert!(!s.is_dirty());
}

#[test]
fn summaries_rejects_invalid_sheet() {
    let mut s = summary_sample();
    let r = run(&mut s, "select.summaries", json!({"sheet": 99}));
    assert!(r.is_err());
}

#[test]
fn summaries_empty_on_new_sheet() {
    let mut s = summary_sample();
    ok(&mut s, "sheet.add", json!({}));
    let val = ok(&mut s, "select.summaries", json!({"sheet": 1}));
    assert_eq!(val["topics"], json!([]));
    assert_eq!(val["sheetIndex"], json!(1));
}

#[test]
fn outline_multi_select_up() {
    let mut s = Session::blank();
    let root = root(&mut s, 0);
    let a = add(&mut s, &root, "甲");
    let b = add(&mut s, &root, "乙");
    let rev = s.doc().revision();
    let v = ok(
        &mut s,
        "outline.multiSelectUp",
        json!({
            "topic": b, "focus": b
        }),
    );
    assert_eq!(v["topics"], json!([a, b]));
    assert_eq!(v["focus"], json!(a));
    assert_eq!(s.doc().revision(), rev);
    let child = add(&mut s, &a, "子");
    let v2 = ok(
        &mut s,
        "outline.multiSelectUp",
        json!({
            "topic": b, "focus": child
        }),
    );
    assert_eq!(v2["topics"], json!([a, child, b]));
    assert_eq!(v2["focus"], json!(a));

    ok(&mut s, "topic.setFolded", json!({"topic":a,"folded":true}));
    let folded = ok(&mut s, "outline.multiSelectUp", json!({"topic":b}));
    assert_eq!(folded["topics"], json!([a, b]));
    assert!(
        run(
            &mut s,
            "outline.multiSelectUp",
            json!({"topic":b,"focus":child})
        )
        .is_err()
    );
    assert_eq!(
        ok(&mut s, "outline.multiSelectUp", json!({"topic":root}))["topics"],
        json!([root])
    );
}

#[test]
fn multi_select_down() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let child = add(&mut s, &a, "子");
    let b = add(&mut s, &r, "乙");
    let v = ok(&mut s, "outline.multiSelectDown", json!({"topic": a}));
    assert_eq!(v["topics"], json!([a, child]));
    let v = ok(&mut s, "outline.multiSelectDown", json!({"topic": b}));
    assert_eq!(v["topics"], json!([b]));
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );
    let v = ok(&mut s, "outline.multiSelectDown", json!({"topic": a}));
    assert_eq!(v["topics"], json!([a, b]));
    ok(&mut s, "sheet.add", json!({}));
    let other = root(&mut s, 1);
    assert!(
        run(
            &mut s,
            "outline.multiSelectDown",
            json!({"topic": a, "focus": other})
        )
        .is_err()
    );
}

#[test]
fn full_screen_is_transient() {
    let mut s = Session::blank();
    assert!(!s.view().full_screen);
    ok(&mut s, "view.fullScreen", json!({}));
    assert!(s.view().full_screen);
    ok(&mut s, "view.fullScreen", json!({}));
    assert!(!s.view().full_screen);
    ok(&mut s, "view.fullScreen", json!({"enabled": true}));
    assert!(s.view().full_screen);
    ok(&mut s, "view.fullScreen", json!({"enabled": true}));
    assert!(s.view().full_screen);
    let r = run(&mut s, "view.fullScreen", json!({"enabled": "bad"}));
    assert!(r.is_err());
    assert!(s.view().full_screen);
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn minimize_is_idempotent() {
    let mut s = Session::blank();

    // 第一次请求最小化
    let r1 = ok(&mut s, "window.minimize", json!({}));
    assert_eq!(r1, json!({"minimized": true}));
    assert!(s.view().minimized);

    // 第二次请求最小化（幂等）
    let r2 = ok(&mut s, "window.minimize", json!({}));
    assert_eq!(r2, json!({"minimized": true}));
    assert!(s.view().minimized);

    // 模拟恢复
    s.sync_minimized(false);
    assert!(!s.view().minimized);

    // 未知参数拒绝且状态保持
    let err = run(&mut s, "window.minimize", json!({"extra": 1}));
    assert!(err.is_err());
    assert!(!s.view().minimized);

    // 无脏标记、无撤销
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn quit_session() {
    let mut s = Session::blank();
    let v = ok(&mut s, "app.quit", json!({}));
    assert_eq!(v["needsConfirmation"], false);
    assert_eq!(v["quitRequested"], false);
    assert!(!s.is_dirty());
    let id = root(&mut s, 0);
    add(&mut s, &id, "甲");
    let v = ok(&mut s, "app.quit", json!({}));
    assert_eq!(v["needsConfirmation"], true);
    assert_eq!(v["quitRequested"], false);
    assert!(run(&mut s, "app.quit", json!({"discardChanges":true})).is_err());
    assert!(s.is_dirty() && s.can_undo());
}

#[test]
fn test_tabs_order_and_switch() {
    let mut s = Session::blank();
    ok(&mut s, "sheet.add", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(s.tabs().count(), 3);
    ok(&mut s, "file.newTab", json!({ "activateIndex": 0 }));
    assert_eq!(s.doc().sheets().len(), 2);
    ok(&mut s, "file.newTab", json!({ "activateIndex": 1 }));
    ok(&mut s, "file.new", json!({}));
    ok(&mut s, "file.newTab", json!({ "activateIndex": 0 }));
    assert_eq!(s.doc().sheets().len(), 2);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
    let info = ok(&mut s, "doc.stats", json!({}));
    assert_eq!(info["active"], 0);
    assert_eq!(info["tabs"].as_array().map_or(0, |a| a.len()), 3);
    let err = run(&mut s, "file.newTab", json!({ "activateIndex": 5 }));
    assert!(err.is_err());
}

#[test]
fn close_middle_tab() {
    let mut s = Session::blank();
    ok(&mut s, "sheet.add", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "sheet.add", json!({}));
    ok(&mut s, "sheet.add", json!({}));
    ok(&mut s, "file.newTab", json!({"activateIndex": 1}));
    let v = ok(&mut s, "file.closeWindow", json!({}));
    assert_eq!(v["tabClosed"], true);
    assert_eq!(s.tab_index(), 1);
    assert_eq!(s.doc().sheets().len(), 3);
    ok(&mut s, "file.newTab", json!({"activateIndex": 0}));
    assert_eq!(s.doc().sheets().len(), 2);
}

#[test]
fn test_close_window_session() {
    // 创建带脏页的会话
    let mut s = Session::blank();
    let _ = ok(&mut s, "sheet.add", json!({}));
    assert!(s.is_dirty(), "sheet.add 后应为脏页");

    // 新建第二个干净标签
    let _ = ok(&mut s, "file.newTab", json!({}));
    assert!(!s.is_dirty(), "新标签应为干净页");

    // 关闭干净页，原脏页保留
    let r = ok(&mut s, "file.closeWindow", json!({}));
    assert_eq!(r["tabClosed"], json!(true));
    assert_eq!(r["needsConfirmation"], json!(false));
    assert_eq!(r["windowCloseRequested"], json!(false));
    assert!(s.is_dirty(), "关闭干净页后原脏页应保留");

    // 拒绝 discardChanges 参数（脏页时不自动关闭）
    assert!(run(&mut s, "file.closeWindow", json!({"discardChanges":true})).is_err());
    let r2 = ok(&mut s, "file.closeWindow", json!({}));
    assert_eq!(r2["tabClosed"], json!(false), "脏页应拒绝关闭");
    assert_eq!(r2["needsConfirmation"], json!(true));
    assert!(s.is_dirty(), "未保存内容受保护");
}

#[test]
fn next_tab_cycles() {
    let mut s = Session::blank();
    let v = ok(&mut s, "window.nextTab", json!({}));
    assert_eq!(v["active"], 0);
    assert!(!s.is_dirty());
    ok(&mut s, "sheet.add", json!({}));
    assert_eq!(s.doc().sheets().len(), 2);
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(s.tab_index(), 2);
    let expected = [0, 1, 2, 0];
    for &e in &expected {
        let v = ok(&mut s, "window.nextTab", json!({}));
        assert_eq!(v["active"], e);
        assert_eq!(s.tab_index(), e);
        if e == 0 {
            assert_eq!(s.doc().sheets().len(), 2);
        } else {
            assert_eq!(s.doc().sheets().len(), 1);
        }
    }
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
    assert!(run(&mut s, "window.nextTab", json!({"x": true})).is_err());
}

#[test]
fn prev_tab_cycles() {
    let mut s = Session::blank();
    // 单页时 prevTab 回到自身（索引 0）
    let v = ok(&mut s, "window.prevTab", json!({}));
    assert_eq!(v["active"], 0);
    assert!(!s.is_dirty());

    // 新建中间页（画布数 2）
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "sheet.add", json!({}));
    // 再新建一页
    ok(&mut s, "file.newTab", json!({}));

    // 三页索引 [0,1,2]，prevTab 循环预期 [1,0,2,1]
    let expected = [1usize, 0, 2, 1];
    for &idx in &expected {
        let v = ok(&mut s, "window.prevTab", json!({}));
        assert_eq!(v["active"], idx);
        assert_eq!(s.tab_index(), idx);
        // 中间页（idx==1）有 2 张画布，其余页 1 张
        let expected = if idx == 1 { 2 } else { 1 };
        assert_eq!(s.doc().sheets().len(), expected);
    }

    // 撤销还原中间页为 1 张画布
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);

    // 多余参数应报错
    assert!(run(&mut s, "window.prevTab", json!({"extra": 1})).is_err());
}

#[test]
fn tab_bar_visibility() {
    let mut s = Session::blank();
    assert!(!s.tab_bar_visible());
    ok(&mut s, "file.newTab", json!({}));
    assert!(s.tab_bar_visible());
    let r = ok(&mut s, "view.tabBar", json!({}));
    assert_eq!(r["enabled"], json!(false));
    assert!(!s.tab_bar_visible());
    ok(&mut s, "window.prevTab", json!({}));
    assert!(!s.tab_bar_visible());
    ok(&mut s, "file.new", json!({}));
    assert!(!s.tab_bar_visible());
    ok(&mut s, "view.tabBar", json!({"enabled": true}));
    assert!(s.tab_bar_visible());
    ok(&mut s, "view.tabBar", json!({"enabled": true}));
    assert!(s.tab_bar_visible());
    assert!(s.confirm_close_tab());
    assert!(s.tab_bar_visible());
    assert!(run(&mut s, "view.tabBar", json!({"enabled": 1})).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn test_beginner_mode() {
    let mut s = Session::blank();
    assert!(!s.view().beginner_mode);

    // 开关：默认关闭 → 开启
    ok(&mut s, "view.beginnerMode", json!({}));
    assert!(s.view().beginner_mode);

    // 再次切换 → 关闭
    ok(&mut s, "view.beginnerMode", json!({}));
    assert!(!s.view().beginner_mode);

    // 显式 enabled=true 幂等
    ok(&mut s, "view.beginnerMode", json!({"enabled": true}));
    assert!(s.view().beginner_mode);
    ok(&mut s, "view.beginnerMode", json!({"enabled": true}));
    assert!(s.view().beginner_mode);

    // 非法参数拒绝
    let r = run(&mut s, "view.beginnerMode", json!({"enabled": "bad"}));
    assert!(r.is_err());

    assert!(s.view().beginner_mode);
    assert!(!s.can_undo());
    assert!(!s.is_dirty());
}

#[test]
fn toolbar_style_persists_across_tabs() {
    let mut s = Session::blank_seeded(7);
    assert!(!s.toolbar_text());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    let id = "view.toolbarStyle";
    let result = ok(&mut s, id, json!({"style":"iconsAndText"}));
    assert_eq!(result["style"], "iconsAndText");
    assert!(s.toolbar_text());
    ok(&mut s, "file.newTab", json!({}));
    assert!(s.toolbar_text());
    ok(&mut s, id, json!({"style":"icons"}));
    ok(&mut s, "window.prevTab", json!({}));
    assert!(!s.toolbar_text());
    ok(&mut s, id, json!({"style":"iconsAndText"}));
    for args in [json!({}), json!({"style":42}), json!({"style":"bad"})] {
        assert!(run(&mut s, id, args).is_err());
        assert!(s.toolbar_text());
    }
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn marker_panel_toggle() {
    let mut s = Session::blank();
    ok(&mut s, "view.markerPanel", json!({}));
    assert_eq!(s.view().format_panel, Some("marker"));
    ok(&mut s, "view.markerPanel", json!({}));
    assert_eq!(s.view().format_panel, None);
    ok(&mut s, "view.markerPanel", json!({"enabled": true}));
    assert_eq!(s.view().format_panel, Some("marker"));
    ok(&mut s, "view.formatPanel.map", json!({}));
    assert_eq!(s.view().format_panel, Some("map"));
    ok(&mut s, "view.markerPanel", json!({"enabled": false}));
    assert_eq!(s.view().format_panel, Some("map"));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn palette_preserves_real_theme_and_manual_background_on_save() {
    let mut s = summary_sample();
    ok(&mut s, "map.background", json!({"value":"#F0FFEE"}));
    let before = s.doc().sheets()[0].extra.clone();
    ok(&mut s, "map.background", json!({"palette":"mist"}));
    let dir = TempDir::new("palette");
    let path = dir.path("mist.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(path.as_ref()).unwrap();
    let after = &reopened.doc().sheets()[0].extra;
    assert_eq!(after["style"], before["style"]);
    assert_eq!(after["theme"]["map"]["properties"]["svg:fill"], "#f2f7f4");
    assert_eq!(
        after["theme"]["centralTopic"]["properties"]["shape-class"],
        before["theme"]["centralTopic"]["properties"]["shape-class"]
    );
    assert_eq!(
        after["theme"]["summaryTopic"],
        before["theme"]["summaryTopic"]
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets()[0].extra, before);
}

#[test]
fn palette_rejects_unrecognized_nested_properties_atomically() {
    for bad in [json!(null), json!([]), json!({"fo:color":{"future":true}})] {
        let mut s = from_content(&json!([{"id":"page","rootTopic":{"id":"root","title":"中心"},"theme":{"subTopic":{"properties":bad}}}]).to_string());
        let before = sheet_field(&s, 0, "theme");
        assert!(run(&mut s, "map.background", json!({"palette":"mist"})).is_err());
        assert_eq!(sheet_field(&s, 0, "theme"), before);
        assert!(!s.is_dirty() && !s.can_undo());
    }
}

#[test]
fn color_theme_switch_and_map_mutual_exclusion() {
    let mut s = Session::blank();

    // 启用 colorTheme
    ok(&mut s, "view.formatPanel.colorTheme", json!({}));
    assert_eq!(s.view().format_panel, Some("colorTheme"));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    // 启用 map，colorTheme 应被互斥关闭
    ok(&mut s, "view.formatPanel.map", json!({}));
    assert_eq!(s.view().format_panel, Some("map"));

    ok(
        &mut s,
        "view.formatPanel.colorTheme",
        json!({"enabled":false}),
    );
    assert_eq!(s.view().format_panel, Some("map"));
    // 再切回 colorTheme，map 应被互斥关闭
    ok(&mut s, "view.formatPanel.colorTheme", json!({}));
    assert_eq!(s.view().format_panel, Some("colorTheme"));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn apply_palette_only_second_sheet() {
    let mut s = Session::blank();

    ok(&mut s, "sheet.add", json!({}));

    // 对第二页应用 bay 调色板
    ok(
        &mut s,
        "map.background",
        json!({"sheet": 1, "palette": "bay"}),
    );

    let applied = sheet_field(&s, 1, "theme").unwrap();
    assert_eq!(applied["map"]["properties"]["svg:fill"], "#f0f5fa");
    assert_eq!(
        applied["map"]["properties"]["multi-line-colors"],
        "#2277ac #138687 #5765ad #b16636"
    );
    assert_eq!(applied["centralTopic"]["properties"]["fo:color"], "#FFFFFF");
    assert_eq!(sheet_field(&s, 0, "theme"), None);
    ok(&mut s, "map.background", json!({"sheet":1,"palette":"bay"}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheet_field(&s, 1, "theme"), None);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(sheet_field(&s, 1, "theme"), Some(applied));
}

#[test]
fn invalid_value_and_out_of_range_not_dirty() {
    let mut s = Session::blank();

    // 越界 sheet 索引
    let r = run(
        &mut s,
        "map.background",
        json!({"sheet": 99, "palette": "bay"}),
    );
    assert!(r.is_err());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    assert!(
        run(
            &mut s,
            "map.background",
            json!({"value":"#ABCDEF","palette":"mist"})
        )
        .is_err()
    );
    // 非法调色板值
    let r = run(
        &mut s,
        "map.background",
        json!({"sheet": 0, "palette": "nonexistent"}),
    );
    assert!(r.is_err());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn readonly_palette_panel_allows_preview_only() {
    let mut s = Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-xmind8-pro-legacy.xmind"),
    )
    .unwrap();
    let cmd = "view.formatPanel.colorTheme";
    ok(&mut s, cmd, json!({}));
    assert_eq!(s.view().format_panel, Some("colorTheme"));
    assert!(matches!(
        run(&mut s, "map.background", json!({"palette":"bay"})),
        Err(CommandError::ReadOnly(_))
    ));
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn colored_branch_preserves_other_real_theme_properties() {
    let mut s = summary_sample();
    let before = sheet_field(&s, 0, "theme").unwrap();
    let mut expected = before.clone();
    expected["map"]["properties"]["multi-line-colors"] = json!("none");
    ok(&mut s, "map.coloredBranch", json!({"value":"none"}));
    assert_eq!(sheet_field(&s, 0, "theme"), Some(expected));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheet_field(&s, 0, "theme"), Some(before));
    assert!(!s.is_dirty());
}

#[test]
fn colored_branch_protects_manual_colors_and_refuses_bad_sheets() {
    let mut s = from_content(
        r##"[{"id":"s","rootTopic":{"id":"r","title":"根"},"style":{"properties":{"multi-line-colors":"#303030 #FFEEFF"}}}]"##,
    );
    let before = s.doc().sheets()[0].extra.clone();
    for args in [
        json!({"value":"none"}),
        json!({"value":"clay"}),
        json!({"sheet":1,"value":"bay"}),
    ] {
        assert!(run(&mut s, "map.coloredBranch", args).is_err());
    }
    assert_eq!(s.doc().sheets()[0].extra, before);
    assert!(!s.can_undo() && !s.is_dirty());
}

#[test]
fn colored_branch_toggle() {
    let mut s = Session::blank();
    let before: Option<Value> = sheet_field(&s, 0, "theme");

    // 应用调色板 "mist"
    ok(&mut s, "map.coloredBranch", json!({"value": "mist"}));
    let t = sheet_field(&s, 0, "theme").unwrap();
    assert_eq!(
        t["map"]["properties"]["multi-line-colors"],
        "#2c8558 #537831 #207779 #97732a"
    );

    // 用 "none" 关闭
    ok(&mut s, "map.coloredBranch", json!({"value": "none"}));
    let t = sheet_field(&s, 0, "theme").unwrap();
    assert_eq!(t["map"]["properties"]["multi-line-colors"], "none");

    // 非法值 "zzz" 应报错
    assert!(run(&mut s, "map.coloredBranch", json!({"value": "zzz"})).is_err());

    // 两次撤销回到初始状态
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheet_field(&s, 0, "theme"), before);
}

#[test]
fn overview_default_hidden() {
    let s = Session::blank();
    assert!(!s.view().overview);
}

#[test]
fn overview_toggle_idempotent() {
    let mut s = Session::blank();
    ok(&mut s, "map.overview", json!({}));
    assert!(s.view().overview);
    ok(&mut s, "map.overview", json!({}));
    assert!(!s.view().overview);
}

#[test]
fn overview_error_on_bad_params() {
    let mut s = Session::blank();
    let r = run(&mut s, "map.overview", json!({"bad": 1}));
    assert!(r.is_err());
}

#[test]
fn overview_explicit_state_preserves_history() {
    let mut s = Session::blank();
    for _ in 0..2 {
        assert_eq!(
            ok(&mut s, "map.overview", json!({"enabled":true}))["enabled"],
            true
        );
        assert!(s.view().overview);
    }
    assert!(run(&mut s, "map.overview", json!({"enabled":"no"})).is_err());
    assert!(s.view().overview);
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn navigate_basic() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "structure.set",
        json!({"topic": r, "structure": "logic.right"}),
    );
    let a = add(&mut s, &r, "A");
    let b = add(&mut s, &r, "B");
    let a1 = add(&mut s, &a, "A1");
    for (from, dir, to) in [
        (&a, "down", &b),
        (&b, "up", &a),
        (&a, "right", &a1),
        (&a1, "left", &a),
    ] {
        let v = ok(
            &mut s,
            "select.navigate",
            json!({"topic": from, "direction": dir}),
        );
        assert_eq!(v["focus"], *to);
        assert_eq!(v["topics"], json!([to]));
    }
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );
    let v = ok(
        &mut s,
        "select.navigate",
        json!({"topic": a, "direction": "right"}),
    );
    assert_eq!(v["focus"], a);
    let v = ok(
        &mut s,
        "select.navigate",
        json!({"topic": a1, "direction": "left"}),
    );
    assert_eq!(v["focus"], r);
}

#[test]
fn navigate_no_side_effect() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "select.navigate",
        json!({"topic": r, "direction": "right"}),
    );
    assert!(!s.can_undo());
    assert!(!s.is_dirty());
}
#[test]
fn navigate_invalid_direction() {
    let mut s = Session::blank_seeded(1);
    let result = run(
        &mut s,
        "select.navigate",
        json!({
            "direction": "diagonal"
        }),
    );
    assert!(result.is_err());
}

#[test]
fn navigate_no_topic_returns_center() {
    let mut s = Session::blank_seeded(1);
    let root = root(&mut s, 0);
    let _a = add(&mut s, &root, "A");

    // 无 topic 参数应回中心
    let v = ok(
        &mut s,
        "select.navigate",
        json!({
            "direction": "down"
        }),
    );
    assert_eq!(v["focus"], json!(root));
}

#[test]
fn navigate_rejects_other_sheet_and_bad_topic() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let r = root(&mut s, 1);
    assert!(
        run(
            &mut s,
            "select.navigate",
            json!({"topic":r,"sheet":0,"direction":"right"})
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "select.navigate",
            json!({"topic":"missing","direction":"right"})
        )
        .is_err()
    );
    assert_eq!(
        ok(
            &mut s,
            "select.navigate",
            json!({"topic":r,"direction":"right"})
        )["sheetIndex"],
        1
    );
}

#[test]
fn select_extend_chain() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    let a1 = add(&mut s, &a, "A1");

    // 第一步：从 r 向右导航到 a
    let v = ok(
        &mut s,
        "select.extend",
        json!({"topic": r, "direction": "right"}),
    );
    assert_eq!(v["topics"], json!([r, a]));

    // 第二步：以 v["topics"] 为选区，向右导航到 a1
    let v2 = ok(
        &mut s,
        "select.extend",
        json!({"topic": v["topics"], "direction": "right"}),
    );
    assert_eq!(v2["topics"], json!([r, a, a1]));

    // 第三步：以新数组为选区，向左导航到 a
    let v3 = ok(
        &mut s,
        "select.extend",
        json!({"topic": v2["topics"], "direction": "left"}),
    );
    assert_eq!(v3["focus"], json!(a));
    assert_eq!(v3["topics"], json!([r, a1, a]));
}
#[test]
fn select_extend_folded_topic_stays() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    let _a1 = add(&mut s, &a, "A1");

    // 折叠 a
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );

    // a 右移应保持 [a]（子节点被折叠不可见）
    let v = ok(
        &mut s,
        "select.extend",
        json!({"topic": r, "direction": "right"}),
    );
    let topics = v["topics"].as_array().unwrap();
    let ids: Vec<&str> = topics.iter().map(|t| t.as_str().unwrap()).collect();
    // 折叠后 a 的子节点不可见，向右到 a 后 topics 只含 [r, a]
    assert_eq!(ids, vec![r.as_str(), a.as_str()]);

    // 从 [r, a] 向右，a 折叠所以无法继续到 a1
    let v2 = ok(
        &mut s,
        "select.extend",
        json!({"topic": v["topics"], "direction": "right"}),
    );
    let topics2 = v2["topics"].as_array().unwrap();
    let ids2: Vec<&str> = topics2.iter().map(|t| t.as_str().unwrap()).collect();
    // 折叠状态下 a 无可见子节点，向右不扩展
    assert_eq!(ids2, vec![r.as_str(), a.as_str()]);
}

#[test]
fn select_extend_validates_the_entire_selection() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let r = root(&mut s, 0);
    let other = root(&mut s, 1);
    for topic in [json!([other, r]), json!(["missing", r]), json!([])] {
        assert!(
            run(
                &mut s,
                "select.extend",
                json!({"topic":topic,"direction":"right"})
            )
            .is_err()
        );
    }
    let v = ok(&mut s, "select.extend", json!({"sheet":1,"direction":"up"}));
    assert_eq!(v["topics"], json!([other]));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn select_extend_vertical_siblings_deduplicate_and_keep_focus() {
    let mut s = Session::blank_seeded(3);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "structure.set",
        json!({"topic":r,"structure":"logic.right"}),
    );
    let a = add(&mut s, &r, "A");
    let b = add(&mut s, &r, "B");
    let v = ok(
        &mut s,
        "select.extend",
        json!({"topic":[a,a],"direction":"down"}),
    );
    assert_eq!(v["topics"], json!([a, b]));
    let v = ok(
        &mut s,
        "select.extend",
        json!({"topic":v["topics"],"direction":"up"}),
    );
    assert_eq!(v["topics"], json!([b, a]));
    assert_eq!(v["focus"], a);
}

#[test]
fn box_select_basic() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    let b = add(&mut s, &r, "B");

    // 正向框选
    let v = ok(
        &mut s,
        "select.boxSelect",
        json!({"sheet": 0, "x1": -500.0, "y1": -500.0, "x2": 500.0, "y2": 500.0}),
    );
    assert_eq!(v["topics"], json!([r, a, b]));

    // 逆向框选（对角任意方向）
    let v2 = ok(
        &mut s,
        "select.boxSelect",
        json!({"sheet": 0, "x1": 500.0, "y1": 500.0, "x2": -500.0, "y2": -500.0}),
    );
    assert_eq!(v, v2);
}

#[test]
fn box_select_folded() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    add(&mut s, &a, "隐藏");
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );

    let v = ok(
        &mut s,
        "select.boxSelect",
        json!({"sheet": 0, "x1": -500.0, "y1": -500.0, "x2": 500.0, "y2": 500.0}),
    );
    // 折叠后子节点不可见，根和折叠主题仍可选
    assert_eq!(v["topics"], json!([r, a]));
}

#[test]
fn box_select_empty_and_invalid() {
    let mut s = Session::blank_seeded(1);
    // 空矩形（退化）
    let e = run(
        &mut s,
        "select.boxSelect",
        json!({"sheet": 0, "x1": 10.0, "y1": 10.0, "x2": 10.0, "y2": 10.0}),
    );
    assert!(e.is_err());

    // 超过 f32 范围
    let e2 = run(
        &mut s,
        "select.boxSelect",
        json!({"sheet": 0, "x1": 0.0, "y1": 0.0, "x2": 1e100, "y2": 1.0}),
    );
    assert!(e2.is_err());

    // 无交集
    let v = ok(
        &mut s,
        "select.boxSelect",
        json!({"sheet": 0, "x1": 9999.0, "y1": 9999.0, "x2": 99999.0, "y2": 99999.0}),
    );
    assert_eq!(v["topics"], json!([]));
    assert!(!s.is_dirty());
}

#[test]
fn box_select_scopes_to_sheet_without_history() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let first = root(&mut s, 0);
    let other = root(&mut s, 1);
    let mut args = json!({"sheet":1,"x1":-9999.5,"x2":9999.0,"y1":-9999,"y2":9999});
    let v = ok(&mut s, "select.boxSelect", args.clone());
    assert_eq!(v["sheetIndex"], 1);
    let topics = v["topics"].as_array().unwrap();
    assert!(topics.contains(&json!(other)));
    assert!(!topics.contains(&json!(first)));
    args["sheet"] = json!(99);
    assert!(run(&mut s, "select.boxSelect", args).is_err());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn add_button_and_undo_redo() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let jia = add(&mut s, &r, "甲");
    add(&mut s, &jia, "乙");
    ok(&mut s, "topic.setFolded", json!({"topic": jia}));
    ok(&mut s, "topic.addByButton", json!({"parent": jia}));
    let t = tree(&mut s, 0);
    assert!(t.contains("甲"));
    assert!(t.contains("乙"));
    let pos_yi = t.find("乙").unwrap();
    let pos_new = t.find("细分主题 2").unwrap();
    assert!(pos_new > pos_yi, "细分主题 2 应在乙之后");
    assert_eq!(t, "中心主题\n  甲\n    乙\n    细分主题 2");
    let folded = ok(&mut s, "topic.get", json!({"topic": jia}));
    assert_eq!(folded["folded"], json!(false));
    ok(&mut s, "edit.undo", json!({}));
    let t2 = tree(&mut s, 0);
    assert!(!t2.contains("细分主题 2"));
    let folded2 = ok(&mut s, "topic.get", json!({"topic": jia}));
    assert_eq!(folded2["folded"], json!(true));
    ok(&mut s, "edit.redo", json!({}));
    let t3 = tree(&mut s, 0);
    assert_eq!(t3, t);
}

#[test]
fn add_button_protected_parent() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let gid = id(&mut s, "场地");
    assert!(!gid.is_empty());
    let r = run(&mut s, "topic.addByButton", json!({"parent": gid}));
    assert!(r.is_err());
    assert!(r.unwrap_err().to_string().contains("概要"));
    assert!(!s.is_dirty());
}

mod button_preferences {
    use super::*;
    #[test]
    fn default_add_topic_button_is_true() {
        let s = Session::blank();
        assert!(s.add_topic_button());
    }

    #[test]
    fn explicit_toggle_off_and_on() {
        let mut s = Session::blank();
        // 显式关闭
        let result = ok(&mut s, "pref.addTopicButton", json!({"enabled": false}));
        assert_eq!(result, json!({"enabled": false}));
        assert!(!s.add_topic_button());
        // 显式开启
        let result = ok(&mut s, "pref.addTopicButton", json!({"enabled": true}));
        assert_eq!(result, json!({"enabled": true}));
        assert!(s.add_topic_button());
    }

    #[test]
    fn toggle_without_param_flips() {
        let mut s = Session::blank();
        // 默认 true，省略参数应切换为 false
        let result = ok(&mut s, "pref.addTopicButton", json!({}));
        assert_eq!(result, json!({"enabled": false}));
        assert!(!s.add_topic_button());
        // 再次切换为 true
        let result = ok(&mut s, "pref.addTopicButton", json!({}));
        assert_eq!(result, json!({"enabled": true}));
        assert!(s.add_topic_button());
    }

    #[test]
    fn reload_preserves_value() {
        let dir = TempDir::new("button-reload");
        let path = dir.0.join("prefs.json");
        let mut s = Session::blank();
        s.load_preferences(path.clone()).unwrap();
        std::fs::write(&path, r#"{"unknown":7}"#).unwrap();
        ok(&mut s, "pref.addTopicButton", json!({"enabled": false}));
        assert!(!s.add_topic_button());
        // 重新加载
        let mut s2 = Session::blank();
        s2.load_preferences(path.clone()).unwrap();
        assert!(!s2.add_topic_button());
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["unknown"], 7);
    }

    #[test]
    fn no_is_dirty_no_can_undo() {
        let mut s = Session::blank();
        ok(&mut s, "pref.addTopicButton", json!({"enabled": false}));
        // 偏好设置不应标记 dirty 或可撤销
        assert!(!s.is_dirty());
        assert!(!s.can_undo());
    }

    #[test]
    fn file_new_tab_and_activate_index() {
        let mut s = Session::blank();
        ok(&mut s, "pref.addTopicButton", json!({"enabled":false}));
        ok(&mut s, "file.newTab", json!({}));
        assert!(!s.add_topic_button());
        ok(&mut s, "pref.addTopicButton", json!({}));
        ok(&mut s, "file.newTab", json!({"activateIndex": 0}));
        assert!(s.add_topic_button());
    }

    #[test]
    fn bad_config_does_not_overwrite() {
        let dir = TempDir::new("session_bad_config");
        let path = dir.0.join("prefs.json");
        let mut bound = Session::blank();
        bound.load_preferences(path.clone()).unwrap();
        // 写入坏内容
        std::fs::write(&path, "not json").unwrap();
        let mut s = Session::blank();
        let result = s.load_preferences(path.clone());
        assert!(result.is_err());
        assert!(run(&mut s, "pref.addTopicButton", json!({})).is_err());
        assert!(run(&mut bound, "pref.addTopicButton", json!({})).is_err());
        assert!(bound.add_topic_button());
        // 文件内容不变
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "not json");
    }

    #[test]
    fn failed_save_preserves_memory_and_file() {
        let dir = TempDir::new("button-limit");
        let path = dir.0.join("prefs.json");
        let source = json!({"extra":"a".repeat(65520)}).to_string();
        std::fs::write(&path, &source).unwrap();
        let mut s = Session::blank();
        s.load_preferences(path.clone()).unwrap();
        assert!(run(&mut s, "pref.addTopicButton", json!({"enabled":false})).is_err());
        assert!(s.add_topic_button());
        assert_eq!(std::fs::read_to_string(path).unwrap(), source);
    }

    #[test]
    fn invalid_param_returns_error() {
        let mut s = Session::blank();
        let result = run(&mut s, "pref.addTopicButton", json!({"enabled": "yes"}));
        assert!(result.is_err());
    }
}

#[test]
fn default_zoom_set_apply_and_tab_switch() {
    let zooms = [50usize, 80, 100, 120, 150, 200, 300];
    for &z in &zooms {
        let mut s = Session::blank();
        assert_eq!(s.default_zoom(), 100);
        ok(&mut s, "pref.defaultZoom", json!({"percent": z}));
        assert_eq!(s.default_zoom(), z);
        assert_eq!(ok(&mut s, "doc.stats", json!({}))["zoom"], json!(1.0),);
        ok(&mut s, "file.newTab", json!({}));
        assert_eq!(
            ok(&mut s, "doc.stats", json!({}))["zoom"],
            json!(z as f64 / 100.0),
        );
        ok(&mut s, "window.prevTab", json!({}));
        assert_eq!(ok(&mut s, "doc.stats", json!({}))["zoom"], json!(1.0),);
        assert!(!s.is_dirty());
    }
}

#[test]
fn default_zoom_invalid_and_missing_keep_previous() {
    let mut s = Session::blank();
    ok(&mut s, "pref.defaultZoom", json!({"percent": 150}));
    assert_eq!(s.default_zoom(), 150);
    for args in [
        json!({}),
        json!({"percent":125}),
        json!({"percent":999}),
        json!({"percent":"100"}),
        json!({"percent":100.5}),
    ] {
        assert!(run(&mut s, "pref.defaultZoom", args).is_err());
        assert_eq!(s.default_zoom(), 150);
        assert!(!s.is_dirty());
    }
}

#[test]
fn default_zoom_persist_reload_and_fixture() {
    let dir = TempDir::new("zoom");
    let path = dir.0.join("prefs.json");
    let mut s = Session::blank();
    s.load_preferences(path.clone()).unwrap();
    ok(&mut s, "pref.addTopicButton", json!({"enabled": false}));
    ok(&mut s, "pref.defaultZoom", json!({"percent": 150}));
    let mut s2 = Session::blank();
    s2.load_preferences(path.clone()).unwrap();
    assert!(!s2.add_topic_button());
    assert_eq!(s2.default_zoom(), 150);
    let stats = ok(&mut s2, "doc.stats", json!({}));
    assert_eq!(stats["defaultZoom"], 150);
    assert_eq!(stats["zoom"], 1.5);
    ok(&mut s2, "view.actualSize", json!({}));
    ok(&mut s2, "file.new", json!({}));
    assert_eq!(ok(&mut s2, "doc.stats", json!({}))["zoom"], 1.5,);
    ok(&mut s2, "view.actualSize", json!({}));
    ok(
        &mut s2,
        "file.open",
        json!({"path": fixture("unknown-fields.xmind")}),
    );
    assert_eq!(ok(&mut s2, "doc.stats", json!({}))["zoom"], 1.5);
    assert!(!s2.is_dirty());
}

#[test]
fn appearance_set_and_verify() {
    let mut s = Session::blank();
    for mode in ["dark", "default", "auto"] {
        let v = ok(&mut s, "pref.appearance", json!({"mode": mode}));
        assert_eq!(v["mode"], mode);
        assert_eq!(s.appearance(), mode);
        let stats = ok(&mut s, "doc.stats", json!({}));
        assert_eq!(stats["appearance"].as_str(), Some(mode));
        assert!(!s.is_dirty());
    }
}

#[test]
fn appearance_shared_across_tabs() {
    let mut s = Session::blank();
    run(&mut s, "file.newTab", json!({})).unwrap();
    ok(&mut s, "pref.appearance", json!({"mode": "dark"}));
    assert_eq!(s.appearance(), "dark");

    for args in [json!({"mode":"neon"}), json!({}), json!({"mode":false})] {
        assert!(run(&mut s, "pref.appearance", args).is_err());
        assert_eq!(s.appearance(), "dark");
    }

    run(&mut s, "window.prevTab", json!({})).unwrap();
    assert_eq!(s.appearance(), "dark");
    assert!(!s.is_dirty());
}

#[test]
fn appearance_persist_and_reload() {
    let dir = TempDir::new("appearance");
    let path = dir.0.join("prefs.json");

    std::fs::write(&path, r#"{"appearance":"neon","defaultZoom":100}"#).unwrap();

    let mut s = Session::blank();
    s.load_preferences(path.clone()).unwrap();
    assert_eq!(s.appearance(), "auto");

    ok(&mut s, "pref.appearance", json!({"mode": "dark"}));

    ok(&mut s, "pref.defaultZoom", json!({"percent": 150}));

    let mut s2 = Session::blank();
    s2.load_preferences(path).unwrap();
    assert_eq!(s2.appearance(), "dark");
    assert_eq!(s2.default_zoom(), 150);
}

mod floating_toolbar_tests {
    use super::*;

    #[test]
    fn test_floating_toolbar_style_and_marker() {
        let mut s = Session::blank_seeded(7);
        let id = root(&mut s, 0);

        // 打开 style 面板
        let r = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "style"
            }),
        );
        assert!(r.is_ok());
        assert_eq!(s.view().format_panel, Some("style"));

        // 重复打开 style 不关闭
        let r2 = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "style"
            }),
        );
        assert!(r2.is_ok());
        assert_eq!(s.view().format_panel, Some("style"));

        // 切换到 marker
        let r3 = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "marker"
            }),
        );
        assert!(r3.is_ok());
        assert_eq!(s.view().format_panel, Some("marker"));
        assert!(!s.is_dirty());
    }

    #[test]
    fn test_floating_toolbar_note_empty() {
        let mut s = Session::blank_seeded(7);
        let id = root(&mut s, 0);

        let r = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "note"
            }),
        );
        assert!(r.is_ok());
        let v = r.unwrap();
        assert_eq!(v["text"].as_str(), Some(""));
        assert_eq!(v["action"].as_str(), Some("note"));
    }

    #[test]
    fn test_floating_toolbar_note_with_content() {
        let mut s = Session::blank_seeded(7);
        let id = root(&mut s, 0);

        // 先插入笔记
        ok(
            &mut s,
            "insert.note",
            json!({
                "topic": id,
                "text":"测试笔记"
            }),
        );
        assert!(s.is_dirty());

        let r = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "note"
            }),
        );
        assert!(r.is_ok());
        let v = r.unwrap();
        assert_eq!(v["text"].as_str(), Some("测试笔记"));

        // undo 一步还原
        ok(&mut s, "edit.undo", json!({}));
        let r2 = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "note"
            }),
        );
        assert!(r2.is_ok());
        assert_eq!(r2.unwrap()["text"].as_str(), Some(""));
    }

    #[test]
    fn test_floating_toolbar_bad_action() {
        let mut s = Session::blank_seeded(7);
        let id = root(&mut s, 0);

        let r = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": id, "action": "unknown"
            }),
        );
        assert!(r.is_err());
    }

    #[test]
    fn test_floating_toolbar_bad_id() {
        let mut s = Session::blank_seeded(7);
        let r = run(
            &mut s,
            "topic.floatingToolbar",
            json!({
                "topic": "nonexistent", "action": "style"
            }),
        );
        assert!(r.is_err());
    }
}

#[test]
fn floating_toolbar_modes() {
    let mut s = Session::blank_seeded(7);
    // 默认回退 always
    assert_eq!(s.floating_toolbar_mode(), "always");

    // 三种合法值均可设置并通过 doc.stats 查询
    for mode in ["always", "reclick", "never"] {
        let v = ok(&mut s, "pref.floatingToolbar", json!({"mode": mode}));
        assert_eq!(v["mode"], mode);
        assert_eq!(s.floating_toolbar_mode(), mode);
        assert_eq!(ok(&mut s, "doc.stats", json!({}))["floatingToolbar"], mode);
    }

    // 非法值拒绝，保留上次状态
    let before = s.floating_toolbar_mode().to_owned();
    let err = run(&mut s, "pref.floatingToolbar", json!({"mode": "bad"}));
    assert!(err.is_err());
    assert_eq!(s.floating_toolbar_mode(), before);
    assert!(!s.is_dirty());

    // 跨重启：序列化后重新加载
    let dir = TempDir::new("float-pref");
    let path = dir.0.join("prefs.json");
    s.load_preferences(path.clone()).unwrap();
    ok(&mut s, "pref.floatingToolbar", json!({"mode":before}));
    let mut s2 = Session::blank_seeded(7);
    s2.load_preferences(path.clone()).unwrap();
    assert_eq!(s2.floating_toolbar_mode(), before);

    // 非法文件值回退 always
    std::fs::write(&path, r#"{"floatingToolbar":"xyz"}"#).unwrap();
    let mut s3 = Session::blank_seeded(7);
    s3.load_preferences(path).unwrap();
    assert_eq!(s3.floating_toolbar_mode(), "always");
}

#[test]
fn test_pref_guideline() {
    let dir = TempDir::new("guide");
    let path = dir.0.join("prefs.json");
    std::fs::write(&path, br#"{"unknownKey":42}"#).unwrap();

    // 先关闭当前标签页的辅助线
    let mut s = Session::blank();
    s.load_preferences(path.clone()).unwrap();
    ok(&mut s, "topic.smartGuideline", json!({"enabled": false}));
    assert!(!s.show_guideline());

    // 打开 pref.guideline，覆盖当前页临时开关
    let r = ok(&mut s, "pref.guideline", json!({"enabled": true}));
    assert_eq!(r["enabled"], json!(true));
    assert_eq!(r["visible"], json!(true));
    assert!(s.show_guideline());

    // 新标签页、切换标签页均保持辅助线可见
    ok(&mut s, "file.newTab", json!({}));
    assert!(s.always_guideline());
    ok(&mut s, "window.prevTab", json!({}));
    assert!(!s.view().smart_guideline);
    assert!(s.show_guideline());
    assert!(!s.is_dirty() && !s.can_undo());

    // 重载偏好后仍保持
    let mut s2 = Session::blank();
    s2.load_preferences(path.clone()).unwrap();
    assert!(s2.always_guideline());
    ok(&mut s2, "topic.smartGuideline", json!({"enabled":false}));
    assert!(s2.show_guideline());

    // 关闭后恢复隐藏
    let r2 = ok(&mut s2, "pref.guideline", json!({}));
    assert_eq!(r2["visible"], json!(false));
    assert!(!s2.show_guideline());

    // 不脏、不入栈
    assert!(!s2.is_dirty());
    assert!(!s2.can_undo());

    // 未知键保留
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["unknownKey"], 42);
    assert_eq!(saved["guideline"], false);
    assert!(run(&mut s2, "pref.guideline", json!({"enabled":"true"})).is_err());
    assert!(!s2.always_guideline());
    std::fs::write(&path, b"{").unwrap();
    assert!(run(&mut s2, "pref.guideline", json!({})).is_err());
    assert!(!s2.always_guideline());
    assert_eq!(std::fs::read(&path).unwrap(), b"{");
}

#[test]
fn select_images() {
    let mut s = Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap();
    let v = ok(&mut s, "select.images", json!({"sheet": 0}));
    let topics = v["topics"].as_array().unwrap();
    assert_eq!(topics.len(), 3);
    assert!(
        topics
            .iter()
            .any(|t| t == "a5ffd21b-2fda-4dd4-8a64-6490a9aaa46d")
    );
    let v1 = ok(&mut s, "select.images", json!({"sheet": 1}));
    assert!(v1["topics"].as_array().unwrap().is_empty());
    assert!(run(&mut s, "select.images", json!({"sheet": 99})).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn test_app_about() {
    let mut s = Session::blank();
    let r = ok(&mut s, "app.about", json!({}));
    assert_eq!(r["name"], json!("Mindmap"));
    assert_eq!(r["version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(r["os"], json!(std::env::consts::OS));
    assert_eq!(r["arch"], json!(std::env::consts::ARCH));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn test_window_list() {
    let mut s = Session::blank();

    ok(&mut s, "file.newTab", json!({}));
    let v = ok(&mut s, "window.list", json!({}));
    assert_eq!(v["active"], 1);
    assert_eq!(v["files"].as_array().unwrap().len(), 2);
    ok(&mut s, "window.list", json!({"activateIndex": 0}));
    assert_eq!(s.tab_index(), 0);
    assert!(run(&mut s, "window.list", json!({"activateIndex": 99})).is_err());
    assert_eq!(s.tab_index(), 0);
}

#[test]
fn test_file_open_recent() {
    let p = fixture("unknown-fields.xmind");
    let mut s = Session::open(&p).unwrap();

    // 新建空白标签页
    ok(&mut s, "file.newTab", json!({}));

    // 打开最近文件，应包含当前文件路径
    assert_eq!(
        ok(&mut s, "file.openRecent", json!({}))["paths"],
        json!([p])
    );

    // 重复打开同一路径，去重后历史仍只有一条
    ok(&mut s, "file.open", json!({"path": p}));
    assert_eq!(
        ok(&mut s, "file.openRecent", json!({}))["paths"],
        json!([p])
    );

    // 打开无效路径，返回错误，历史不变
    assert!(run(&mut s, "file.open", json!({"path": ""})).is_err());
    assert_eq!(
        ok(&mut s, "file.openRecent", json!({}))["paths"],
        json!([p])
    );
}

#[test]
fn test_clear_recent() {
    let p = fixture("unknown-fields.xmind");
    let mut s = Session::open(&p).unwrap();
    assert_eq!(
        ok(&mut s, "file.openRecent", json!({}))["paths"],
        json!([p])
    );
    assert_eq!(ok(&mut s, "file.clearRecent", json!({}))["cleared"], 1);
    // 幂等：再次清空返回 cleared=0
    assert_eq!(ok(&mut s, "file.clearRecent", json!({}))["cleared"], 0);
    // 清空后 openRecent 无路径
    assert_eq!(ok(&mut s, "file.openRecent", json!({}))["paths"], json!([]));
    // 当前文件不受影响
    assert_eq!(s.path(), Some(p.as_path()));
    assert!(!s.is_dirty());
}

#[test]
fn show_branch_only() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &a, "乙");
    add(&mut s, &r, "丙");
    let rev = s.doc().revision();

    ok(&mut s, "view.showBranchOnly", json!({"topic": a}));
    assert_eq!(s.outline_rows(0).len(), 2); // 甲 + 乙

    assert_eq!(ok(&mut s, "select.all", json!({}))["topics"], json!([a, b]));
    // 非法主题
    let bad = run(&mut s, "view.showBranchOnly", json!({"topic": "zzz"}));
    assert!(bad.is_err());
    assert_eq!(s.outline_rows(0).len(), 2); // 不变

    // 省略 topic 恢复全部
    ok(&mut s, "view.showBranchOnly", json!({}));
    assert_eq!(s.outline_rows(0).len(), 4); // 甲乙丙 + root
    assert_eq!(s.doc().revision(), rev);
}

#[test]
fn test_app_preferences() {
    let mut s = Session::blank();
    ok(&mut s, "pref.appearance", json!({"mode": "dark"}));
    ok(&mut s, "pref.guideline", json!({"enabled": true}));
    let result = run(&mut s, "app.preferences", json!({}));
    assert!(result.is_ok());
    let v = result.unwrap();
    assert_eq!(v["appearance"], "dark");
    assert_eq!(v["guideline"], true);
    assert!(!s.is_dirty());
}

#[test]
fn key_assist_session() {
    let mut s = Session::blank();

    // 大纲页
    let result = ok(
        &mut s,
        "tools.keyAssist",
        json!({"page":"大纲","query":"OUTLINE.INDENT"}),
    );
    let items = result["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "outline.indent");
    assert_eq!(items[0]["connected"], true);

    // 演说页
    let result = ok(
        &mut s,
        "tools.keyAssist",
        json!({"page":"演说","query":"pitch.next"}),
    );
    let items = result["items"].as_array().unwrap();
    let pitch = items.iter().find(|i| i["id"] == "pitch.next").unwrap();
    assert_eq!(
        pitch["connected"],
        mm_session::commands::find("pitch.next").is_some()
    );
    assert!(pitch["shortcut"].as_str().unwrap().contains("Space"));

    // 非法页
    assert!(run(&mut s, "tools.keyAssist", json!({"page":"未知"})).is_err());
}

#[test]
fn test_window_zoom() {
    let mut s = Session::blank();
    assert!(!s.view().maximized);
    let r = ok(&mut s, "window.zoom", json!({}));
    assert_eq!(r["enabled"], json!(true));
    assert!(s.view().maximized);
    ok(&mut s, "file.newTab", json!({}));
    assert!(s.view().maximized);
    let r = ok(&mut s, "window.zoom", json!({"enabled": false}));
    assert_eq!(r["enabled"], json!(false));
    assert!(!s.view().maximized);
    assert!(!s.is_dirty());
}

#[test]
fn test_select_relationships() {
    let mut s = Session::open(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind"),
    )
    .unwrap();
    let v = ok(&mut s, "select.relationships", json!({}));
    assert_eq!(v["relationships"][0], "2ct1l359r4ufocq3psdn6pgrso");
    assert_eq!(v["relationships"][1], "7ouuh4m2352alqeb0ufpmgvsht");
    assert!(!s.is_dirty());
    let bad = run(&mut s, "select.relationships", json!({"sheet": 99}));
    assert!(bad.is_err());
    let mut b = Session::blank();
    let empty = ok(&mut b, "select.relationships", json!({}));
    assert_eq!(empty["relationships"].as_array().unwrap().len(), 0);
}

#[test]
fn test_edit_relationship_title() {
    let mut s = Session::open(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/sdk-swift-example0-two-sheets-image.xmind"),
    )
    .unwrap();
    let rels = s.doc().sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    let obj = rels
        .iter()
        .find(|o| o["id"] == "8efd1fe9-5cf2-4c48-a615-8d8a09ab38b5")
        .unwrap();
    assert_eq!(obj["titleUnedited"], json!(true));
    let original = s.doc().clone();
    let res = ok(
        &mut s,
        "rel.editTitle",
        json!({
            "sheet": 0,
            "relationship": "8efd1fe9-5cf2-4c48-a615-8d8a09ab38b5",
            "title": "新标题"
        }),
    );
    assert_eq!(res["changed"], json!(true));
    let rels = s.doc().sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    let obj = rels
        .iter()
        .find(|o| o["id"] == "8efd1fe9-5cf2-4c48-a615-8d8a09ab38b5")
        .unwrap();
    assert_eq!(obj["title"], json!("新标题"));
    assert!(obj.get("titleUnedited").is_none());
    assert_eq!(
        obj["controlPoints"],
        original.sheets()[0].extra["relationships"][0]["controlPoints"]
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&original));
    let rels = s.doc().sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    let obj = rels
        .iter()
        .find(|o| o["id"] == "8efd1fe9-5cf2-4c48-a615-8d8a09ab38b5")
        .unwrap();
    assert_eq!(obj["titleUnedited"], json!(true));
    ok(&mut s, "edit.redo", json!({}));
    let rels = s.doc().sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    let obj = rels
        .iter()
        .find(|o| o["id"] == "8efd1fe9-5cf2-4c48-a615-8d8a09ab38b5")
        .unwrap();
    assert_eq!(obj["title"], json!("新标题"));
    let err = run(
        &mut s,
        "rel.editTitle",
        json!({
            "sheet": 0, "relationship": "no-such-id", "title": "x"
        }),
    );
    assert!(err.is_err());
}

#[test]
fn summary_resize_session() {
    let mut s = Session::open(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    )
    .unwrap();
    let id = "e26891e0-ccfe-4fd2-a17d-f87a84302dd4";
    let p = "b802e9b4-5823-4959-aaf2-277960434259";
    let parent = s.doc().find(p).unwrap();

    // 初始范围 (0,2)
    ok(
        &mut s,
        "summary.resize",
        json!({"topic": id, "start": 1, "end": 2}),
    );
    let range_str = s
        .doc()
        .topic(parent)
        .unwrap()
        .extra
        .get("summaries")
        .unwrap()
        .as_array()
        .unwrap()[0]["range"]
        .as_str()
        .unwrap();
    assert_eq!(range_str, "(1,2)");

    // undo 恢复 (0,2)
    ok(&mut s, "edit.undo", json!({}));
    let range_str = s
        .doc()
        .topic(parent)
        .unwrap()
        .extra
        .get("summaries")
        .unwrap()
        .as_array()
        .unwrap()[0]["range"]
        .as_str()
        .unwrap();
    assert_eq!(range_str, "(0,2)");

    // redo 恢复 (1,2)
    ok(&mut s, "edit.redo", json!({}));
    let range_str = s
        .doc()
        .topic(parent)
        .unwrap()
        .extra
        .get("summaries")
        .unwrap()
        .as_array()
        .unwrap()[0]["range"]
        .as_str()
        .unwrap();
    assert_eq!(range_str, "(1,2)");

    let snapshot = s.doc().clone();
    for (topic, start, end) in [(id, 1, 3), (id, 2, 1), (p, 1, 2)] {
        assert!(
            run(
                &mut s,
                "summary.resize",
                json!({"topic":topic,"start":start,"end":end})
            )
            .is_err()
        );
        assert!(snapshot.content_eq(s.doc()));
    }
}

#[test]
fn rel_reset_points() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/sdk-swift-example0-two-sheets-image.xmind");
    let mut s = Session::open(&path).unwrap();

    let original = s.doc().clone();
    let id = "8efd1fe9-5cf2-4c48-a615-8d8a09ab38b5";

    // 前置断言：该联系确实有 controlPoints
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_some()
    );

    // 首次执行：移除 controlPoints，changed = true
    assert_eq!(
        ok(&mut s, "rel.resetPoints", json!({ "relationship": id }))["changed"],
        true
    );
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_none()
    );

    // 重复执行：无变更，changed = false
    assert_eq!(
        ok(&mut s, "rel.resetPoints", json!({ "relationship": id }))["changed"],
        false
    );

    // undo 恢复 controlPoints
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_some()
    );

    assert!(s.doc().content_eq(&original));
    // redo 再次删除
    ok(&mut s, "edit.redo", json!({}));
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_none()
    );

    // 无效 id 返回错误
    assert!(
        run(
            &mut s,
            "rel.resetPoints",
            json!({ "relationship": "bad-id" })
        )
        .is_err()
    );
}

#[test]
fn reset_rejects_unknown_point_data() {
    let mut s = from_content(
        r#"[{"id":"page","rootTopic":{"id":"root"},"relationships":[{"id":"r","controlPoints":{"0":{"x":0,"y":2,"other":4}}}]}]"#,
    );
    let original = s.doc().clone();
    assert!(run(&mut s, "rel.resetPoints", json!({"relationship":"r"})).is_err());
    assert!(s.doc().content_eq(&original));
    assert!(!s.is_dirty());
}

#[test]
fn test_minimize_all() {
    let mut s = Session::blank();
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(ok(&mut s, "window.minimizeAll", json!({}))["tabs"], 2);
    assert!(s.tabs().all(|t| t.view().minimized));
    ok(&mut s, "file.newTab", json!({}));
    assert!(s.tabs().all(|t| t.view().minimized));
    s.sync_minimized(false);
    assert!(s.tabs().all(|t| !t.view().minimized));
    assert!(s.tabs().all(|t| !t.is_dirty()));
}

#[test]
fn bring_all_front_resets_minimized() {
    let mut s = Session::blank();
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "window.minimizeAll", json!({}));
    ok(&mut s, "window.bringAllFront", json!({}));
    assert!(s.tabs().all(|t| !t.view().minimized && !t.is_dirty()));
    // 未知参数报错且不恢复状态
    let before = s.tabs().count();
    ok(&mut s, "window.minimizeAll", json!({}));
    let err = run(&mut s, "window.bringAllFront", json!({"bad": 1}));
    assert!(err.is_err());
    assert!(s.tabs().all(|t| t.view().minimized));
    assert_eq!(s.tabs().count(), before);
}

#[test]
fn test_open_home() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let result = run(&mut s, "file.openHome", json!({})).unwrap();
    assert_eq!(result["paths"], json!([fixture("unknown-fields.xmind")]));
    assert_eq!(s.path(), Some(fixture("unknown-fields.xmind").as_path()));
    assert!(!s.is_dirty());
    // 未知参数应拒绝
    let err = run(&mut s, "file.openHome", json!({"extra": 1}));
    assert!(err.is_err());
}

#[test]
fn test_home_recent() {
    let p = fixture("unknown-fields.xmind");
    let mut s = Session::open(&p).unwrap();

    // 默认列表模式
    let val = run(&mut s, "home.recent", json!({})).unwrap();
    assert_eq!(val["paths"], json!([p]));
    assert_eq!(val["grid"], json!(false));

    // 栅格模式
    let val = run(&mut s, "home.recent", json!({"grid": true})).unwrap();
    assert_eq!(val["paths"], json!([p]));
    assert_eq!(val["grid"], json!(true));

    // 错误类型参数
    assert!(run(&mut s, "home.recent", json!({"grid": 123})).is_err());

    // 无脏数据
    assert!(!s.is_dirty());
}

#[test]
fn test_home_search() {
    let p = fixture("unknown-fields.xmind");
    let mut s = Session::open(&p).unwrap();
    let q = fixture("plan-7-sheets.xmind");
    ok(&mut s, "file.open", json!({"path":q}));

    // 空查询返回全部最近文件
    let r = ok(&mut s, "home.search", json!({"query": ""}));
    assert_eq!(r["paths"], json!([q, p]));
    assert!(
        r.get("folders")
            .and_then(Value::as_array)
            .unwrap()
            .is_empty()
    );

    // 按文件名搜索
    let r = ok(&mut s, "home.search", json!({"query": " UnKnoWN "}));
    assert_eq!(r["paths"], json!([p]));
    // 按文件夹名搜索，folders 去重且有序
    let r = ok(&mut s, "home.search", json!({"query": "synthetic"}));
    assert_eq!(r["folders"], json!([p.parent().unwrap()]));
    assert_eq!(r["paths"], json!([q, p]));
    // 无匹配
    let r = ok(&mut s, "home.search", json!({"query": "zzzzz"}));
    assert!(r.get("paths").and_then(Value::as_array).unwrap().is_empty());
    assert!(
        r.get("folders")
            .and_then(Value::as_array)
            .unwrap()
            .is_empty()
    );

    assert_eq!(s.path(), Some(q.as_path()));
    assert!(!s.is_dirty());
}

#[test]
fn legacy_warning_command() {
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/real");

    // 旧版 XML 样本
    let legacy_samples = [
        "xmindparser-xmind8-pro-legacy.xmind",
        "xmind-sdk-javascript-features-legacy.xmind",
    ];
    for name in &legacy_samples {
        let p = corpus.join(name);
        let mut s = Session::open(&p).unwrap();
        let result = ok(&mut s, "file.legacyWarning", json!({}));
        assert_eq!(result.get("legacy"), Some(&json!(true)));
        let warning = result.get("warning").and_then(|v| v.as_str());
        assert!(warning.is_some(), "旧版文件应返回警告文本");
        assert!(warning.unwrap().contains("旧版 XML"));
        assert!(!s.is_dirty(), "查询不应弄脏文档");
        assert!(matches!(s.access(), Access::ReadOnly(_)));
    }

    // 同时有 json 和 xml 不算旧版
    let p = corpus.join("xmindparser-zen-attachment-callout.xmind");
    let mut s = Session::open(&p).unwrap();
    let access = s.access().clone();
    let result = ok(&mut s, "file.legacyWarning", json!({}));
    assert_eq!(result.get("legacy"), Some(&json!(false)));
    assert_eq!(result.get("warning"), Some(&json!(null)));
    assert!(!s.is_dirty());
    assert_eq!(*s.access(), access);
}

#[test]
fn legacy_warning_encrypted_boundary() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/sdk-swift-example1-encrypted.xmind");
    let mut s = Session::open(&p).unwrap();
    let v = ok(&mut s, "file.legacyWarning", json!({}));
    assert!(matches!(s.access(), Access::ReadOnly(_)));
    assert_eq!(v, json!({"legacy":false,"warning":null}));
}

#[test]
fn test_home_open_folder() {
    let p = fixture("unknown-fields.xmind");
    let mut s = Session::open(&p).unwrap();

    // 正常路径：在最近记录中
    let val = ok(&mut s, "home.openFolder", json!({"path": p}));
    let abs = std::path::absolute(&p).unwrap();
    assert_eq!(val["path"].as_str().unwrap(), abs.to_str().unwrap());
    assert_eq!(
        val["folder"].as_str().unwrap(),
        abs.parent().unwrap().to_str().unwrap(),
    );

    // 不在最近记录
    let p2 = fixture("plan-7-sheets.xmind");
    assert!(run(&mut s, "home.openFolder", json!({"path": p2})).is_err());
    ok(&mut s, "file.clearRecent", json!({}));
    assert!(run(&mut s, "home.openFolder", json!({"path": p})).is_err());
    assert_eq!(s.path(), Some(p.as_path()));
    assert!(!s.is_dirty());
}

#[test]
fn zen_toggle_session() {
    let mut s = Session::blank();

    // 进入专注模式
    let v = ok(&mut s, "zen.toggle", json!({}));
    assert_eq!(v["enabled"], true);
    assert_eq!(v["fullScreen"], true);
    assert_eq!(s.view().zen, Some(false));
    assert!(s.view().full_screen);

    // 幂等：再次进入不改变
    let v = ok(&mut s, "zen.toggle", json!({"enabled": true}));
    assert_eq!(v["enabled"], true);
    assert_eq!(s.view().zen, Some(false));

    // 退出专注模式，还原 full_screen
    let v = ok(&mut s, "zen.toggle", json!({"enabled": false}));
    assert_eq!(v["enabled"], false);
    assert_eq!(v["fullScreen"], false);
    assert_eq!(s.view().zen, None);
    assert!(!s.view().full_screen);

    // 大纲视图下进入失败
    ok(&mut s, "view.outliner", json!({}));
    let r = run(&mut s, "zen.toggle", json!({}));
    assert!(r.is_err());

    // 脏标记与撤销
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn test_zen_appearance_session() {
    let mut s = Session::blank();

    // 未进入专注模式时调用应拒绝
    let r = run(&mut s, "zen.appearance", json!({"style": "dark"}));
    assert!(r.is_err(), "未进入专注模式时应返回错误");

    // 进入专注模式
    ok(&mut s, "zen.toggle", json!({}));
    assert!(s.view().zen.is_some(), "toggle 后 zen 应为 Some");

    // 非法风格应拒绝
    let r = run(&mut s, "zen.appearance", json!({"style": "neon"}));
    assert!(r.is_err(), "非法风格应返回错误");

    // 逐一测试全部有效风格
    for style in &["original", "light", "dark", "white", "black"] {
        let v = ok(&mut s, "zen.appearance", json!({"style": style}));
        assert_eq!(v["style"].as_str(), Some(*style));
        assert_eq!(s.view().zen_style, *style);
    }

    // 操作后不应弄脏会话、不应产生撤销记录
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn test_zen_shortcuts_session() {
    let mut s = Session::blank();
    assert!(run(&mut s, "zen.shortcuts", json!({})).is_err());
    ok(&mut s, "zen.toggle", json!({}));
    let v = ok(&mut s, "zen.shortcuts", json!({}));
    assert_eq!(v["enabled"], true);
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .contains(&json!(["添加子主题", "Tab"]))
    );
    // 显式关闭
    let v = ok(&mut s, "zen.shortcuts", json!({"enabled": false}));
    assert_eq!(v["enabled"], false);
    // 错误参数
    let r = run(&mut s, "zen.shortcuts", json!({"enabled": "bad"}));
    assert!(r.is_err());
    ok(&mut s, "zen.shortcuts", json!({}));
    assert!(s.view().zen_keys);
    ok(&mut s, "zen.toggle", json!({}));
    assert!(!s.view().zen_keys);
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn zen_timer_toggle() {
    let mut s = Session::blank();
    assert!(run(&mut s, "zen.timer", json!({})).is_err());
    ok(&mut s, "zen.toggle", json!({}));
    assert!(s.view().zen_timer);
    ok(&mut s, "zen.timer", json!({}));
    assert!(!s.view().zen_timer);
    let v = ok(&mut s, "zen.timer", json!({}));
    assert_eq!(v["enabled"], json!(true));
    assert!(v["seconds"].as_u64().is_some());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    let v2 = ok(&mut s, "zen.timer", json!({"enabled": false}));
    assert_eq!(v2["enabled"], json!(false));

    let bad = run(&mut s, "zen.timer", json!({"enabled": "x"}));
    assert!(bad.is_err());
}

#[test]
fn zen_marker_popover_session() {
    let mut s = Session::blank();
    // 未进入专注模式时拒绝
    assert!(run(&mut s, "zen.markerPopover", json!({})).is_err());
    let panel = s.view().format_panel;
    ok(&mut s, "zen.toggle", json!({}));
    // 打开标记弹层
    let v = ok(&mut s, "zen.markerPopover", json!({}));
    assert_eq!(v["enabled"], true);
    let v = ok(&mut s, "zen.markerPopover", json!({"enabled":true}));
    assert_eq!(v["enabled"], true);
    // 关闭
    let v = ok(&mut s, "zen.markerPopover", json!({"enabled": false}));
    assert_eq!(v["enabled"], false);
    assert_eq!(s.view().zen_popup, None);
    ok(&mut s, "zen.markerPopover", json!({}));
    assert_eq!(s.view().zen_popup, Some("marker"));
    assert_eq!(s.view().format_panel, panel);
    ok(&mut s, "zen.toggle", json!({}));
    assert_eq!(s.view().zen_popup, None);
    // 文档未脏、不可撤销
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn test_zen_popover_session() {
    let mut s = Session::blank();

    // 非专注时拒绝
    let r = run(&mut s, "zen.stylePopover", json!({}));
    assert!(r.is_err());

    // 进入专注
    ok(&mut s, "zen.toggle", json!({}));
    assert_eq!(s.view().zen, Some(false));
    assert!(!s.is_dirty());
    assert!(!s.can_undo());

    // 打开标记弹层
    ok(&mut s, "zen.markerPopover", json!({ "enabled": true }));
    assert_eq!(s.view().zen_popup, Some("marker"));

    // 打开样式弹层，与标记互斥
    ok(&mut s, "zen.stylePopover", json!({ "enabled": true }));
    assert_eq!(s.view().zen_popup, Some("style"));

    // 关闭非活动弹层（marker）不能误关当前活动的 style
    ok(&mut s, "zen.markerPopover", json!({ "enabled": false }));
    assert_eq!(s.view().zen_popup, Some("style"));

    // 关闭活动弹层
    ok(&mut s, "zen.stylePopover", json!({ "enabled": false }));
    assert_eq!(s.view().zen_popup, None);

    // 退出专注清空弹层
    ok(&mut s, "zen.markerPopover", json!({ "enabled": true }));
    assert_eq!(s.view().zen_popup, Some("marker"));
    ok(&mut s, "zen.toggle", json!({}));
    assert_eq!(s.view().zen, None);
    assert_eq!(s.view().zen_popup, None);
}

mod pitch;

mod office;
mod pdf;
mod raster;

#[test]
fn svg_export_reports_skipped_relationships() {
    let rel_sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind");
    let mut s = Session::open(&rel_sample).unwrap();
    let dir = TempDir::new("svg-rel-report");
    let path = dir.path("rel.svg");
    let v = ok(&mut s, "file.export.svg", json!({ "path": path }));
    // P1 攻坚后关系线已渲染为贝塞尔曲线+标题文本（见 p1_export.rs 的逐元素断言），
    // skipped* 归零；端点缺失的关系线仍会如实计入 skipped*。
    assert_eq!(v["skippedRelationships"], 0);
    assert_eq!(v["skippedRelationshipTitles"], 0);
    assert_eq!(v["renderedRelationships"], 2);
}

// P1 攻坚并行批次测试模块（占位，各批次在其中追加真实行为测试）。
mod p1_ai;
mod p1_edit;
mod p1_elements;
mod p1_export;
mod p1_layout;
mod p1_media;
mod p1_relzone;
