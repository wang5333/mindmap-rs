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
