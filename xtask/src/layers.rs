//! 分层检查。
//!
//! 每个 crate 属于一层，只能依赖更低层的 crate，所以文档、文件读写、布局和
//! 编辑逻辑永远不会依赖窗口和显卡，可以无界面运行和测试。
//! 第三方依赖逐个 crate 列白名单，新增依赖必须改这张表，等于强制过一次审查。

use crate::Result;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

pub struct Layer {
    pub package: &'static str,
    pub level: u8,
    /// 允许直接依赖的第三方 crate（含开发依赖）。
    pub external: &'static [&'static str],
}

/// 新建 crate 时在这里登记。数字越小越底层。
pub const LAYERS: &[Layer] = &[
    // L0：纯数据
    Layer {
        package: "mm-model",
        level: 0,
        external: &["serde_json"],
    },
    Layer {
        package: "mm-catalog",
        level: 0,
        external: &[],
    },
    // L1：文件格式、样式计算；L2：布局
    Layer {
        package: "mm-format-xmind",
        level: 1,
        external: &["serde", "serde_json", "sha2", "getrandom", "zip"],
    },
    // roxmltree：OPML、FreeMind 导入用的只读 XML 解析，MIT OR Apache-2.0，纯 Rust。
    Layer {
        package: "mm-import",
        level: 1,
        external: &["roxmltree"],
    },
    Layer {
        package: "mm-style",
        level: 1,
        external: &["serde_json"],
    },
    Layer {
        package: "mm-layout",
        level: 2,
        external: &[],
    },
    // L3：导出。resvg 和 image（MIT 或 Apache-2.0）用已有纯 Rust 功能集渲染和编解码图片。
    // zip 与 mm-format-xmind 用的是同一个（见 workspace.dependencies），写 docx/xlsx/pptx 包。
    Layer {
        package: "mm-export",
        level: 3,
        external: &["serde_json", "resvg", "image", "zip"],
    },
    // L4：引擎（命令注册表、事务、保存）
    Layer {
        package: "mm-session",
        level: 4,
        // time：按系统本地日期划分专注时长，MIT OR Apache-2.0，仅调用系统时间接口。
        external: &["serde_json", "time", "image"],
    },
    // L5：给 AI Agent 的接口（MCP 服务、连到窗口的通道）
    // getrandom：生成连接口令，MIT OR Apache-2.0。
    Layer {
        package: "mm-agent",
        level: 5,
        external: &["serde_json", "getrandom"],
    },
    // L6：入口（命令行、桌面端）
    Layer {
        package: "mm-cli",
        level: 6,
        external: &["serde_json"],
    },
    Layer {
        package: "mm-desktop",
        level: 6,
        // eframe：窗口、显卡和界面（winit + wgpu + egui）；rfd：系统文件对话框。
        // 其余三个只在测试里用。
        // muda：macOS 顶部菜单栏，Apache-2.0 OR MIT，只在 macOS 上编译；它新带进来的
        // crossbeam-channel、crossbeam-utils、keyboard-types 都是 MIT OR Apache-2.0，
        // 原生部分只用系统的 AppKit（经 objc2，eframe 已在用），不带别的原生库。
        external: &[
            "eframe",
            "rfd",
            "muda",
            "serde_json",
            "egui_kittest",
            "egui_system_font_provider",
            "image",
        ],
    },
    // 工具
    // resvg：`cargo xtask compare` 把 SVG 转成位图和原版缩略图并排，Apache-2.0 OR MIT，纯 Rust。
    Layer {
        package: "xtask",
        level: 9,
        external: &["serde_json", "sha2", "resvg"],
    },
];

pub fn run(root: &Path) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata 失败：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let metadata: Value = serde_json::from_slice(&output.stdout)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata 没有 packages")?;
    let level_of = |name: &str| LAYERS.iter().find(|l| l.package == name);

    let mut problems = Vec::new();
    for package in packages {
        let name = package["name"].as_str().unwrap_or_default();
        let Some(layer) = level_of(name) else {
            problems.push(format!("{name} 没有在 xtask/src/layers.rs 里登记层级"));
            continue;
        };
        for dep in package["dependencies"].as_array().into_iter().flatten() {
            let dep_name = dep["name"].as_str().unwrap_or_default();
            match level_of(dep_name) {
                Some(lower) if lower.level < layer.level => {}
                Some(lower) => problems.push(format!(
                    "{name}（L{}）不能依赖 {dep_name}（L{}）：只能依赖更低的层",
                    layer.level, lower.level
                )),
                None if layer.external.contains(&dep_name) => {}
                None => problems.push(format!(
                    "{name} 新增了第三方依赖 {dep_name}：审查许可证和原生依赖后，加到 layers.rs 的白名单"
                )),
            }
        }
    }
    for layer in LAYERS {
        if !packages.iter().any(|p| p["name"] == layer.package) {
            problems.push(format!("layers.rs 里登记的 {} 不存在", layer.package));
        }
    }

    if problems.is_empty() {
        println!(
            "✓ 分层：{} 个 crate 的依赖方向和第三方依赖都符合登记",
            packages.len()
        );
        Ok(())
    } else {
        Err(problems.join("\n  ").into())
    }
}
