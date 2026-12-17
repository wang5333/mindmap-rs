//! 提交前的总检查。任何一步不过都不算完成。

use crate::{Result, conform, corpus, layers, parity};
use std::path::Path;
use std::process::Command;

pub fn run(root: &Path) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let steps: [(&str, &[&str]); 3] = [
        ("格式", &["fmt", "--all", "--check"]),
        (
            "Clippy",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
        ),
        ("测试", &["test", "--workspace", "--locked", "--quiet"]),
    ];
    for (name, args) in steps {
        println!("── {name}：cargo {}", args.join(" "));
        let status = Command::new(&cargo).args(args).current_dir(root).status()?;
        if !status.success() {
            return Err(format!("{name}没有通过").into());
        }
        println!("✓ {name}");
    }
    layers::run(root)?;
    parity::run(root, true)?;
    corpus::run(root)?;
    conform::run(root, &["--check".to_string()])?;
    println!("\n✓ 全部通过");
    Ok(())
}
