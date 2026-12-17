//! 工程检查工具。用法：`cargo xtask <子命令>`。

mod bundle;
mod compare;
mod conform;
mod corpus;
mod gate;
mod icon;
mod layers;
mod parity;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "\
cargo xtask <子命令>

  gate              提交前的总检查：格式、Clippy、测试、分层、清单、样本库、原版行为对照
  layers            检查 crate 之间的依赖方向和第三方依赖白名单
  parity [--check]  生成 docs/parity-checklist.md；--check 只检查它是否过期
  corpus            核对样本库清单里每个文件的摘要
  conform [--check] [--lock] [筛选词...]
                    原版行为对照：按 conformance/cases/ 的用例重做操作并比对，生成 docs/conformance.md；
                    --check 只检查报告是否过期、已锁定的用例有没有退步；--lock 把新一致的用例锁定；
                    给筛选词时只打印 ID 含该词的用例结果，不写文件
  bundle            把桌面端打成 macOS 应用包（仅供本机试用）
  icon              从 crates/desktop/assets/icon.svg 重新生成各尺寸图标位图
  compare [文件或目录...] [--only] [--sheet N] [--out 目录]
                    把样本库里每份原版文件的缩略图和我们的渲染并排输出到 tmp/compare/；
                    另外给出的文件一并对比，--only 表示只对比另外给出的
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let outcome = match args.first().map(String::as_str) {
        Some("gate") => gate::run(&root),
        Some("layers") => layers::run(&root),
        Some("parity") => parity::run(&root, args.iter().any(|a| a == "--check")),
        Some("corpus") => corpus::run(&root),
        Some("conform") => conform::run(&root, &args[1..]),
        Some("bundle") => bundle::run(&root),
        Some("icon") => icon::run(&root),
        Some("compare") => compare::run(&root, &args[1..]),
        _ => {
            print!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("✗ {error}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}
