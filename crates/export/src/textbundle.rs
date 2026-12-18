//! TextBundle 导出（.textbundle 目录与 .textpack 压缩包）。
//!
//! 写法为本软件自定、未经原版确认：包里的 text.md 就是 Markdown 导出的文本，
//! info.json 写 TextBundle 第 2 版要求的 version/type/transient/creatorIdentifier。

use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// TextBundle 的 info.json 内容。
pub const TEXTBUNDLE_INFO: &str = r#"{"version":2,"type":"net.daringfireball.markdown","transient":false,"creatorIdentifier":"mindmap-rs"}"#;

/// 把 Markdown 文本打成 .textpack（zip 包）：info.json + text.md。
pub fn textpack(markdown: &str) -> Result<Vec<u8>, String> {
    textpack_with_assets(markdown, &[])
}

/// 把 Markdown 文本及 `assets/<文件名>` 资源一起打成 .textpack（zip 包）。
pub fn textpack_with_assets(
    markdown: &str,
    assets: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in [
        ("info.json", TEXTBUNDLE_INFO.as_bytes()),
        ("text.md", markdown.as_bytes()),
    ] {
        out.start_file(name, options).map_err(|e| e.to_string())?;
        out.write_all(data).map_err(|e| e.to_string())?;
    }
    for (asset_name, data) in assets {
        let entry_name = if asset_name.starts_with("assets/") {
            asset_name.clone()
        } else {
            format!("assets/{asset_name}")
        };
        out.start_file(entry_name.as_str(), options)
            .map_err(|e| e.to_string())?;
        out.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
}
