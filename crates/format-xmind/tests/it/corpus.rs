//! 对样本库里的每个文件做往返检查。
//!
//! 下限只许升不许降：加进一个能通过的样本就把下限加一，以后任何改动让通过数
//! 变少都会失败。

use mm_format_xmind::{Access, open, package_diff};
use serde_json::Value;
use std::path::PathBuf;

/// 至少要有这么多个样本通过重写检查。
const ROUNDTRIP_FLOOR: usize = 12;
/// 其中至少要有这么多个是原版生成的。目前是 10：`corpus/real/` 有 13 份原版文件，
/// 其中 3 份登记为只读（两份 XML 一代、一份加密文件）。
const REAL_ROUNDTRIP_FLOOR: usize = 10;

#[test]
fn corpus_files_behave_as_registered() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();

    let mut failures = Vec::new();
    let (mut passed, mut passed_real, mut gaps) = (0, 0, Vec::new());
    for entry in manifest["files"].as_array().unwrap() {
        let path = entry["path"].as_str().unwrap();
        let expect = entry["expect"].as_str().unwrap();
        let original = std::fs::read(dir.join(path)).unwrap();
        let outcome = check(&original, expect);
        match (expect, outcome) {
            ("known-gap", Ok(())) => gaps.push(format!("{path}：现在能通过了，可以改成 roundtrip")),
            ("known-gap", Err(why)) => gaps.push(format!("{path}：{why}")),
            (_, Err(why)) => failures.push(format!("{path}：{why}")),
            ("roundtrip", Ok(())) => {
                passed += 1;
                passed_real += usize::from(entry["origin"] == "xmind-app");
            }
            _ => {}
        }
    }

    println!("重写检查通过 {passed} 个，其中原版生成 {passed_real} 个");
    for gap in &gaps {
        println!("已知缺口　{gap}");
    }
    assert!(
        failures.is_empty(),
        "样本不符合登记的预期：\n{}",
        failures.join("\n")
    );
    at_least(passed, ROUNDTRIP_FLOOR, "通过重写检查的样本");
    at_least(passed_real, REAL_ROUNDTRIP_FLOOR, "通过重写检查的原版样本");
}

fn at_least(actual: usize, floor: usize, what: &str) {
    assert!(actual >= floor, "{what}只有 {actual} 个，低于下限 {floor}");
}

fn check(original: &[u8], expect: &str) -> Result<(), String> {
    let opened = open(original.to_vec()).map_err(|e| e.to_string())?;
    if opened.package.source() != Some(original) {
        return Err("原样另存的数据和原文件不同".into());
    }
    match (expect, opened.package.access()) {
        ("readonly", Access::ReadOnly(_)) => Ok(()),
        ("readonly", Access::Editable) => Err("预期只读，实际可编辑".into()),
        (_, Access::ReadOnly(reason)) => Err(format!("预期可编辑，实际只读（{reason}）")),
        (_, Access::Editable) => {
            let doc = opened.document.ok_or("没有读出文档")?;
            let rewritten = opened.package.write(&doc).map_err(|e| e.to_string())?;
            let diff = package_diff(original, &rewritten, 5).map_err(|e| e.to_string())?;
            if !diff.is_empty() {
                return Err(format!("重写后内容变了：{}", diff.join("；")));
            }
            let reread = open(rewritten).map_err(|e| e.to_string())?;
            match reread.document {
                Some(again) if again.content_eq(&doc) => Ok(()),
                _ => Err("重写后的文件读回来与原文档不一致".into()),
            }
        }
    }
}
