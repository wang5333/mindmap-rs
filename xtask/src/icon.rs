//! 应用图标：从矢量源 `crates/desktop/assets/icon.svg` 生成各尺寸位图和 macOS 的 `.icns`。
//!
//! - `cargo xtask icon`：重新生成 `crates/desktop/assets/icon-<尺寸>.png`（窗口图标用其中的 256）。
//! - `cargo xtask bundle` 会调用 [`icns`]，用系统自带的 `iconutil` 打成 `.icns`。

use crate::Result;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 仓库里保存的位图尺寸。
const SIZES: [u32; 7] = [16, 32, 64, 128, 256, 512, 1024];

fn source(root: &Path) -> PathBuf {
    root.join("crates/desktop/assets/icon.svg")
}

/// 把矢量源画成边长为 `size` 的位图。
fn render(svg: &[u8], size: u32) -> Result<Pixmap> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default(), &usvg::Resolvers::default())?;
    let mut pixmap = Pixmap::new(size, size).ok_or("图标尺寸无效")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

pub fn run(root: &Path) -> Result<()> {
    let svg = std::fs::read(source(root))?;
    let dir = root.join("crates/desktop/assets");
    for size in SIZES {
        let path = dir.join(format!("icon-{size}.png"));
        render(&svg, size)?.save_png(&path)?;
        println!("✓ {}", path.display());
    }
    Ok(())
}

/// 生成 `.icns` 到 `out`。iconset 的文件名和尺寸是 `iconutil` 规定的。
pub fn icns(root: &Path, out: &Path) -> Result<()> {
    let svg = std::fs::read(source(root))?;
    let iconset = root.join("target/release/bundle/Mindmap.iconset");
    if iconset.exists() {
        std::fs::remove_dir_all(&iconset)?;
    }
    std::fs::create_dir_all(&iconset)?;
    for base in [16u32, 32, 128, 256, 512] {
        render(&svg, base)?.save_png(iconset.join(format!("icon_{base}x{base}.png")))?;
        render(&svg, base * 2)?.save_png(iconset.join(format!("icon_{base}x{base}@2x.png")))?;
    }
    let status = Command::new("iconutil")
        .args(["--convert", "icns", "--output"])
        .arg(out)
        .arg(&iconset)
        .status()?;
    if !status.success() {
        return Err("iconutil 没能生成 .icns".into());
    }
    Ok(())
}
