//! PDF 导出：把画布（或大纲、演说）栅格化为 JPEG 页，装进最小 PDF。
//!
//! 写法为本软件自定、未经原版确认。导图页复用图片导出的栅格化管线；
//! 大纲、演说内容排成文字页。选项来自 `ViewState::pdf`。

use super::*;
use mm_export::{PdfImagePage, RasterFormat, RasterOptions, text_image_page};

const PDF_NOTE: &str = "写法为本软件自定、未经原版确认：每页是一张 JPEG 图像，页面大小等于像素尺寸；大纲和演说内容排成文字页，不做分页";

pub(super) fn export_pdf(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_pdf_with(session, args, || {})
}

pub(super) fn background(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = flag(args, "enabled")
        .ok_or_else(|| CommandError::BadArgs("缺少布尔参数 enabled".into()))?;
    session.view.pdf.background = enabled;
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn scope(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let scope_arg = text(args, "scope");
    let scale_arg = index(args, "scale");
    if scope_arg.is_none() && scale_arg.is_none() {
        return Err(CommandError::BadArgs("scope 和 scale 至少提供一个".into()));
    }
    let next_scope = match scope_arg {
        None => session.view.pdf.scope,
        Some("current") => "current",
        Some("all") => "all",
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "scope 仅支持 current 或 all，收到 {other}"
            )));
        }
    };
    let next_scale = match scale_arg {
        None => session.view.pdf.scale,
        Some(1) => 1,
        Some(2) => 2,
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "scale 仅支持 1 或 2，收到 {other}"
            )));
        }
    };
    session.view.pdf.scope = next_scope;
    session.view.pdf.scale = next_scale;
    Ok(json!({
        "scope": next_scope,
        "scale": next_scale,
    }))
}

fn export_pdf_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err(CommandError::BadArgs(
            "导出 PDF 的路径要以 .pdf 结尾".into(),
        ));
    }
    let content = text(args, "content").unwrap_or("map");
    if !matches!(content, "map" | "outline" | "pitch") {
        return Err(CommandError::BadArgs(format!(
            "content 仅支持 map、outline、pitch，收到 {content}"
        )));
    }
    let index = sheet(session, args)?;
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let indices: Vec<usize> = if session.view().pdf.scope == "all" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![index]
    };
    let scale = session.view().pdf.scale.clamp(1, 2);
    let background = session.view().pdf.background;
    let mut pages: Vec<PdfImagePage> = Vec::new();
    for &i in &indices {
        match content {
            "map" => pages.push(map_page(session, i, scale, background)?),
            "outline" => pages.push(outline_page(session, i)?),
            _ => pages.extend(pitch_pages(session, i)?),
        }
    }
    let bytes = mm_export::pdf_from_jpegs(&pages)
        .ok_or_else(|| CommandError::BadArgs("没有可导出的页面".into()))?;
    before_write();
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "content": content,
        "pages": pages.len(),
        "bytes": bytes.len(),
        "unconfirmed": PDF_NOTE,
    }))
}

fn map_page(
    session: &Session,
    index: usize,
    scale: u32,
    background: bool,
) -> Result<PdfImagePage, CommandError> {
    let (layout, adornments) = super::export_helpers::layout_with_adornments(session, index)?;
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let mut options = RasterOptions {
        scale,
        ..Default::default()
    };
    if !background {
        options.background = Some([255, 255, 255]);
    }
    let overlays = super::export_helpers::export_overlays(session, index, false);
    let (jpeg, width, height, _) = mm_export::rasterize_full(
        &options,
        None,
        RasterFormat::Jpeg,
        &mm_export::SceneInput {
            doc: session.doc(),
            layout: &layout,
            image: &image,
            adornments: Some(&adornments),
            overlays: &overlays,
        },
    )
    .map_err(CommandError::BadArgs)?;
    Ok(PdfImagePage {
        jpeg,
        width,
        height,
    })
}

fn outline_page(session: &Session, index: usize) -> Result<PdfImagePage, CommandError> {
    let doc = session.doc();
    let sheet = doc
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let title = sheet.title.clone().unwrap_or_default();
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<(TopicKey, usize)> = Vec::new();
    if let Some(t) = doc.topic(sheet.root) {
        for &child in t.children().iter().rev() {
            stack.push((child, 0));
        }
    }
    while let Some((key, depth)) = stack.pop() {
        let Some(t) = doc.topic(key) else { continue };
        lines.push((depth, t.title_str().replace(['\r', '\n'], " ")));
        for &child in t.children().iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    text_image_page(&title, &lines).map_err(CommandError::BadArgs)
}

/// 演说版式页面：先序遍历、每主题一页，套用统一幻灯片版式（标题/面包屑/列表/缩略图）。
/// 与 `export.powerpoint` 共用 `mm_export::pitch_pages` 序列。
fn pitch_pages(session: &Session, index: usize) -> Result<Vec<PdfImagePage>, CommandError> {
    let slides = mm_export::pitch_pages(session.doc(), index);
    if slides.is_empty() {
        return Err(CommandError::BadArgs("找不到这张画布".into()));
    }
    // 导图缩略：全图 SVG（含附加物），缩放后嵌进幻灯片右侧。
    let (layout, adornments) = super::export_helpers::layout_with_adornments(session, index)?;
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let thumb = mm_export::svg_full(
        session.doc(),
        &layout,
        &image,
        Some(&adornments),
        &mm_export::Overlays::default(),
    );
    let background = layout.background.to_hex();
    let mut pages = Vec::with_capacity(slides.len());
    for slide in &slides {
        let svg = mm_export::pitch_page_svg(slide, &background, Some(&thumb));
        let (jpeg, width, height) =
            mm_export::svg_to_raster(&svg, RasterFormat::Jpeg).map_err(CommandError::BadArgs)?;
        pages.push(PdfImagePage {
            jpeg,
            width,
            height,
        });
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mm-pdf-race-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    #[test]
    fn export_pdf_refuses_concurrently_created_target_without_overwrite() {
        let dir = temp_dir("toctou");
        let path = dir.join("out.pdf");
        let marker = b"KEEP-EXISTING-MARKER";
        let mut session = Session::blank_seeded(1);
        let mut args = Args::new();
        args.insert("path".into(), json!(path.to_str().expect("utf8 path")));

        let err = export_pdf_with(&mut session, &args, || {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .expect("受控同步点独占创建标记文件");
            f.write_all(marker).expect("写入标记内容");
        })
        .expect_err("未授权覆盖时，落盘前并发创建的目标必须被拒绝");

        assert!(
            matches!(err, CommandError::BadArgs(_)),
            "预期 BadArgs，实际：{err:?}"
        );
        assert_eq!(
            fs::read(&path).expect("读取标记文件"),
            marker,
            "标记文件内容必须保持不变"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
