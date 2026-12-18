//! PDF 导出：把画布（或大纲、演说）栅格化为 JPEG 页，装进最小 PDF。
//!
//! 写法为本软件自定、未经原版确认。导图页复用图片导出的栅格化管线；
//! 大纲、演说内容排成文字页。选项来自 `ViewState::pdf`。

use super::*;
use mm_export::{PdfImagePage, RasterFormat, RasterOptions, text_image_page};

const PDF_NOTE: &str = "写法为本软件自定、未经原版确认：每页是一张 JPEG 图像，页面大小等于像素尺寸；大纲和演说内容排成文字页，不做分页";

pub(super) fn export_pdf(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    if path.exists() && flag(args, "overwrite") != Some(true) {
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
    store::write_atomic(path, &bytes)?;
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
    let layout = layout_sheet(session.doc(), index, &EstimateMeasurer, &Metrics::default())
        .ok_or_else(|| CommandError::BadArgs("无法计算布局".into()))?;
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let mut options = RasterOptions {
        scale,
        ..Default::default()
    };
    if !background {
        options.background = Some([255, 255, 255]);
    }
    let (jpeg, width, height, _) = mm_export::rasterize(
        &options,
        None,
        RasterFormat::Jpeg,
        session.doc(),
        &layout,
        &image,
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

/// 演说内容的页面：和演说模式一样，每个普通子主题算一页，按先序遍历。
fn pitch_pages(session: &Session, index: usize) -> Result<Vec<PdfImagePage>, CommandError> {
    let doc = session.doc();
    let sheet = doc
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let mut pages = Vec::new();
    let mut stack = vec![sheet.root];
    while let Some(key) = stack.pop() {
        let Some(t) = doc.topic(key) else { continue };
        let bullets: Vec<(usize, String)> = t
            .children()
            .iter()
            .filter_map(|&k| doc.topic(k))
            .map(|c| (0, c.title_str().to_string()))
            .collect();
        pages.push(text_image_page(t.title_str(), &bullets).map_err(CommandError::BadArgs)?);
        for &child in t.children().iter().rev() {
            stack.push(child);
        }
    }
    Ok(pages)
}
