use super::*;

fn zip_names(bytes: &[u8]) -> String {
    // zip 的本地文件头里文件名不压缩，直接找即可。
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn export_word_writes_a_docx_package() {
    let dir = TempDir::new("word-export");
    let path = dir.path("out.docx");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.word", json!({"path": path}));
    assert_eq!(v["topics"], 8);
    assert_eq!(v["skippedTopics"], 0);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "是 zip 包");
    let names = zip_names(&bytes);
    assert!(names.contains("word/document.xml"));
    assert!(names.contains("[Content_Types].xml"));

    assert!(
        run(&mut s, "export.word", json!({"path": path})).is_err(),
        "不悄悄覆盖"
    );
    ok(
        &mut s,
        "export.word",
        json!({"path": path, "overwrite": true}),
    );
    assert!(run(&mut s, "export.word", json!({"path": dir.path("x.txt")})).is_err());
}

#[test]
fn export_excel_writes_an_xlsx_package() {
    let dir = TempDir::new("excel-export");
    let path = dir.path("out.xlsx");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.excel", json!({"path": path}));
    assert_eq!(v["topics"], 8);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "是 zip 包");
    let names = zip_names(&bytes);
    assert!(names.contains("xl/workbook.xml"));
    assert!(names.contains("xl/worksheets/sheet1.xml"));
    assert!(run(&mut s, "export.excel", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.excel",
        json!({"path": path, "overwrite": true}),
    );
    assert!(run(&mut s, "export.excel", json!({"path": dir.path("x.docx")})).is_err());
}

#[test]
fn export_powerpoint_writes_a_pptx_package() {
    let dir = TempDir::new("ppt-export");
    let path = dir.path("out.pptx");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.powerpoint", json!({"path": path}));
    assert_eq!(v["topics"], 8);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "是 zip 包");
    let names = zip_names(&bytes);
    assert!(names.contains("ppt/presentation.xml"));
    assert!(names.contains("ppt/slides/slide1.xml"));
    assert!(names.contains("ppt/slides/slide8.xml"));
    assert!(run(&mut s, "export.powerpoint", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.powerpoint",
        json!({"path": path, "overwrite": true}),
    );
    assert!(
        run(
            &mut s,
            "export.powerpoint",
            json!({"path": dir.path("x.ppt")})
        )
        .is_err()
    );
}

#[test]
fn export_textbundle_writes_directory_and_textpack() {
    let dir = TempDir::new("textbundle-export");
    let bundle = dir.path("out.textbundle");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.textBundle", json!({"path": bundle}));
    assert_eq!(v["topics"], 8);
    let info = std::fs::read_to_string(format!("{bundle}/info.json")).unwrap();
    assert!(info.contains("net.daringfireball.markdown"));
    let text = std::fs::read_to_string(format!("{bundle}/text.md")).unwrap();
    assert!(text.contains("发布会"));
    assert!(run(&mut s, "export.textBundle", json!({"path": bundle})).is_err());
    ok(
        &mut s,
        "export.textBundle",
        json!({"path": bundle, "overwrite": true}),
    );

    let pack = dir.path("out.textpack");
    ok(&mut s, "export.textBundle", json!({"path": pack}));
    let bytes = std::fs::read(&pack).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let names = zip_names(&bytes);
    assert!(names.contains("text.md") && names.contains("info.json"));
    assert!(
        run(
            &mut s,
            "export.textBundle",
            json!({"path": dir.path("x.md")})
        )
        .is_err()
    );
}

#[test]
fn export_task_excel_counts_only_valid_tasks() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"任务甲","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"todo","progress":0.5,"priority":3,"start":1735689600000,"due":1735862400000,"duration":86400000,"assignees":["张三"]}}]},
            {"id":"b","title":"任务乙","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"done"}}]},
            {"id":"c","title":"不是任务","extensions":[{"provider":"org.xmind.ui.task","content":{}}]}
        ]}}"#,
    );
    let dir = TempDir::new("task-excel");
    let path = dir.path("tasks.xlsx");
    let v = ok(&mut s, "export.taskExcel", json!({"path": path}));
    assert_eq!(v["tasks"], 2, "没有 status/progress 的不算有效任务");
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    assert!(zip_names(&bytes).contains("xl/worksheets/sheet1.xml"));
    assert!(run(&mut s, "export.taskExcel", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.taskExcel",
        json!({"path": path, "overwrite": true}),
    );
}

#[test]
fn export_task_calendar_writes_valid_ics_for_tasks() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"任务甲,含逗号","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"todo","progress":0.5,"start":1735689600000,"due":1735862400000,"assignees":["张三"]}}]},
            {"id":"b","title":"任务乙","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"done"}}]},
            {"id":"c","title":"不是任务","extensions":[{"provider":"org.xmind.ui.task","content":{}}]}
        ]}}"#,
    );
    let dir = TempDir::new("task-ics");
    let path = dir.path("tasks.ics");
    let v = ok(&mut s, "export.taskCalendar", json!({"path": path}));
    assert_eq!(v["tasks"], 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("BEGIN:VCALENDAR\r\n"));
    assert!(text.ends_with("END:VCALENDAR\r\n"));
    assert_eq!(text.matches("BEGIN:VTODO\r\n").count(), 2);
    assert!(text.contains("SUMMARY:任务甲\\,含逗号\r\n"));
    assert!(text.contains("DTSTART;VALUE=DATE:20250101\r\n"));
    assert!(text.contains("DUE;VALUE=DATE:20250103\r\n"));
    assert!(text.contains("PERCENT-COMPLETE:50\r\n"));
    assert!(text.contains("STATUS:COMPLETED\r\n"));
    assert!(run(&mut s, "export.taskCalendar", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.taskCalendar",
        json!({"path": path, "overwrite": true}),
    );
    assert!(
        run(
            &mut s,
            "export.taskCalendar",
            json!({"path": dir.path("x.txt")})
        )
        .is_err()
    );
}
