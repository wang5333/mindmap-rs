//! 样本库检查。
//!
//! `corpus/manifest.json` 记录每个样本的来源和内容摘要。样本一旦登记就不应再变，
//! 这里核对摘要，并拒绝没有登记的样本，保证所有人测的是同一批文件。

use crate::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;

pub fn run(root: &Path) -> Result<()> {
    let corpus = root.join("corpus");
    let manifest: Value = serde_json::from_slice(&std::fs::read(corpus.join("manifest.json"))?)?;
    let files = manifest["files"]
        .as_array()
        .ok_or("manifest.json 里没有 files")?;

    let mut problems = Vec::new();
    let mut listed = HashSet::new();
    let (mut from_app, mut synthetic) = (0, 0);
    for entry in files {
        let path = entry["path"].as_str().unwrap_or_default();
        listed.insert(path.to_string());
        match entry["origin"].as_str() {
            Some("xmind-app") => from_app += 1,
            Some("synthetic") => synthetic += 1,
            other => problems.push(format!("{path} 的 origin 无效：{other:?}")),
        }
        if !matches!(
            entry["expect"].as_str(),
            Some("roundtrip" | "readonly" | "known-gap")
        ) {
            problems.push(format!("{path} 的 expect 无效：{}", entry["expect"]));
        }
        match std::fs::read(corpus.join(path)) {
            Ok(bytes) => {
                let actual = hex(&Sha256::digest(&bytes));
                if entry["sha256"].as_str() != Some(actual.as_str()) {
                    problems.push(format!("{path} 的摘要与登记不符，实际是 {actual}"));
                }
            }
            Err(e) => problems.push(format!("{path} 读不了：{e}")),
        }
    }

    for dir in ["real", "synthetic"] {
        for file in std::fs::read_dir(corpus.join(dir))? {
            let name = file?.file_name().to_string_lossy().into_owned();
            let relative = format!("{dir}/{name}");
            if name.ends_with(".xmind") && !listed.contains(&relative) {
                let digest = hex(&Sha256::digest(std::fs::read(corpus.join(&relative))?));
                problems.push(format!(
                    "{relative} 没有登记到 manifest.json（sha256: {digest}）"
                ));
            }
        }
    }

    if !problems.is_empty() {
        return Err(problems.join("\n  ").into());
    }
    println!("✓ 样本库：原版生成 {from_app} 份，合成 {synthetic} 份，摘要全部一致");
    if from_app == 0 {
        println!("  ⚠ 还没有任何原版生成的样本，文件兼容性目前只在合成数据上验证过");
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
