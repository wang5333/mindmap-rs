//! 把桌面端打成 macOS 应用包（`.app`）。
//!
//! 只做本机试用的包：临时签名，没有公证，不能直接分发给别人。
//! 产品名称还没定，这里用工作名。
//!
//! 图标从 `crates/desktop/assets/icon.svg` 现场生成（见 `icon.rs`）。
//! `Info.plist` 声明能打开 `.xmind`，但处理级别是 Alternate（备选）：
//! 只出现在「打开方式」里，不会抢走系统给 `.xmind` 设的默认应用。

use crate::Result;
use std::path::Path;
use std::process::Command;

const APP_NAME: &str = "Mindmap";
const BUNDLE_ID: &str = "local.mindmap-rs.desktop";

pub fn run(root: &Path) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err("应用包目前只支持在 macOS 上生成".into());
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--release", "--locked", "--package", "mm-desktop"])
        .current_dir(root)
        .status()?;
    if !status.success() {
        return Err("桌面端没有编译通过".into());
    }

    let app = root.join(format!("target/release/bundle/{APP_NAME}.app"));
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    std::fs::create_dir_all(&macos)?;
    std::fs::copy(root.join("target/release/mindmap"), macos.join("mindmap"))?;
    std::fs::write(contents.join("Info.plist"), info_plist())?;
    let resources = contents.join("Resources");
    std::fs::create_dir_all(&resources)?;
    crate::icon::icns(root, &resources.join(format!("{APP_NAME}.icns")))?;

    // 临时签名：让本机的系统愿意运行它。分发给别人需要开发者证书和公证。
    let signed = Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(&app)
        .status()
        .is_ok_and(|status| status.success());
    println!("✓ 已生成 {}", app.display());
    if !signed {
        println!("  ⚠ 临时签名没有成功，首次打开可能被系统拦下");
    }
    Ok(())
}

fn info_plist() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>{APP_NAME}</string>
  <key>CFBundleDisplayName</key><string>{APP_NAME}</string>
  <key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>
  <key>CFBundleExecutable</key><string>mindmap</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>CFBundleIconFile</key><string>{APP_NAME}</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>思维导图文件（.xmind）</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>CFBundleTypeExtensions</key><array><string>xmind</string></array>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSTypeIsPackage</key><false/>
    </dict>
  </array>
</dict>
</plist>
"#
    )
}
