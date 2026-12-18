//! 导出扩展与文本编辑工具命令：图片导出内容/品牌/按主分支拆分/去水印、
//! 分支导出、专区导出、复制为图片、拼写检查、听写与写作工具。

use super::{Args, flag, id_of, required_topic, sheet, text, topic, write_export};
use crate::{CommandError, Session};
use mm_export::RasterFormat;
use mm_layout::{EstimateMeasurer, Metrics, layout_branch, layout_sheet};
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};
use std::path::Path;

const IMAGE_CONTENT_KEY: &str = "imageExportContent";
const IMAGE_BRANDING_KEY: &str = "imageExportBranding";
const REMOVE_WATERMARK_KEY: &str = "exportRemoveWatermark";

// ---- 1. export.image.content ----

pub(super) fn image_content(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let current = session
        .preference(IMAGE_CONTENT_KEY)
        .and_then(Value::as_str)
        .unwrap_or("currentSheet")
        .to_string();
    let mode = match text(args, "content") {
        None => current,
        Some(v @ ("currentSheet" | "allSheets" | "branch")) => {
            session.set_preference(IMAGE_CONTENT_KEY, json!(v))?;
            v.to_string()
        }
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "content 应为 currentSheet、allSheets 或 branch，收到 {other}"
            )));
        }
    };
    Ok(json!({
        "content": mode,
        "sheets": session.doc().sheets().len(),
    }))
}

// ---- 2. export.image.branding ----

pub(super) fn image_branding(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let prev = session.preference(IMAGE_BRANDING_KEY).cloned();
    let prev_enabled = prev
        .as_ref()
        .and_then(|v| v.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let prev_text = prev
        .as_ref()
        .and_then(|v| v.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("Mindmap")
        .to_string();
    let prev_pos = prev
        .as_ref()
        .and_then(|v| v.get("position"))
        .and_then(Value::as_str)
        .unwrap_or("bottomRight")
        .to_string();

    let enabled = flag(args, "enabled").unwrap_or(!prev_enabled);
    let brand_text = match text(args, "text") {
        Some(t) => t.to_string(),
        None => prev_text,
    };
    let position = match text(args, "position") {
        None => prev_pos,
        Some(p @ ("bottomRight" | "bottomLeft" | "bottomCenter")) => p.to_string(),
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "position 应为 bottomRight、bottomLeft 或 bottomCenter，收到 {other}"
            )));
        }
    };

    let state = json!({
        "enabled": enabled,
        "text": brand_text,
        "position": position,
    });
    session.set_preference(IMAGE_BRANDING_KEY, state.clone())?;
    Ok(state)
}

// ---- 3. export.image.splitByMainBranch ----

pub(super) fn split_by_main_branch(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let dir_str = text(args, "directory")
        .ok_or_else(|| CommandError::BadArgs("缺少 directory 参数".into()))?;
    if dir_str.trim().is_empty() {
        return Err(CommandError::BadArgs("输出目录不能为空".into()));
    }
    let dir = Path::new(dir_str);
    let format = match text(args, "format").unwrap_or("png") {
        f @ ("png" | "jpeg" | "svg") => f,
        other => {
            return Err(CommandError::BadArgs(format!(
                "format 应为 png、jpeg 或 svg，收到 {other}"
            )));
        }
    };
    let overwrite = flag(args, "overwrite") == Some(true);
    let sheet_idx = sheet(session, args)?;
    let root = session.doc().sheets()[sheet_idx].root;
    let branches: Vec<TopicKey> = session
        .doc()
        .topic(root)
        .map(|t| t.children().to_vec())
        .unwrap_or_default();
    if branches.is_empty() {
        return Err(CommandError::BadArgs("当前画布没有主分支可拆分导出".into()));
    }
    std::fs::create_dir_all(dir)?;

    let mut files = Vec::with_capacity(branches.len());
    for (idx, branch_key) in branches.into_iter().enumerate() {
        let title = session
            .doc()
            .topic(branch_key)
            .map(|t| t.title_str().to_string())
            .unwrap_or_else(|| format!("branch-{}", idx + 1));
        let safe_name = sanitize_filename(&title, idx + 1);
        let file_path = dir.join(format!("{:02}-{safe_name}.{format}", idx + 1));
        let (width, height, topics) = render_branch_to_path(
            session, sheet_idx, branch_key, &file_path, format, overwrite,
        )?;
        files.push(json!({
            "topic": id_of(session, branch_key),
            "title": title,
            "path": file_path.display().to_string(),
            "width": width,
            "height": height,
            "topics": topics,
        }));
    }

    Ok(json!({
        "directory": dir.display().to_string(),
        "sheetIndex": sheet_idx,
        "format": format,
        "count": files.len(),
        "files": files,
    }))
}

// ---- 4. export.removeWatermark ----

pub(super) fn remove_watermark(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let current = session
        .preference(REMOVE_WATERMARK_KEY)
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    session.set_preference(REMOVE_WATERMARK_KEY, json!(enabled))?;
    let sheet_idx = sheet(session, args)?;
    let has_watermark = session.doc().sheets()[sheet_idx]
        .extra
        .get("extensions")
        .and_then(Value::as_array)
        .is_some_and(|exts| {
            exts.iter().any(|e| {
                e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.watermark")
            })
        });
    Ok(json!({
        "enabled": enabled,
        "sheetWatermarkPresent": has_watermark,
    }))
}

// ---- 5. export.branch ----

pub(super) fn export_branch(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let sheet_idx = session
        .doc()
        .sheet_of(key)
        .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    if path_str.trim().is_empty() {
        return Err(CommandError::BadArgs("导出路径不能为空".into()));
    }
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    let format = detect_branch_format(text(args, "format"), path)?;

    match format {
        "png" | "jpeg" | "svg" => {
            let (width, height, topics) =
                render_branch_to_path(session, sheet_idx, key, path, format, overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": format,
                "path": path.display().to_string(),
                "width": width,
                "height": height,
                "topics": topics,
            }))
        }
        "markdown" => {
            let result = mm_export::markdown(session.doc(), key);
            write_export(path, result.text.as_bytes(), overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": "markdown",
                "path": path.display().to_string(),
                "topics": result.topics,
            }))
        }
        "opml" => {
            let title = session
                .doc()
                .topic(key)
                .map(|t| t.title_str().to_string())
                .unwrap_or_default();
            let result = mm_export::opml(session.doc(), key, &title);
            write_export(path, result.text.as_bytes(), overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": "opml",
                "path": path.display().to_string(),
                "topics": result.topics,
            }))
        }
        "pdf" => {
            // 分支 PDF：真实分支图（含分支内附加物）装进单页 PDF。
            let (layout, adornments) =
                super::export_helpers::branch_layout_adornments(session, sheet_idx, key)?;
            let image = |name: &str| -> Option<Vec<u8>> {
                session.package().entry_bytes(name).ok().flatten()
            };
            let overlays = super::export_helpers::export_overlays(session, sheet_idx, false);
            let (jpeg, width, height, _) = mm_export::rasterize_full(
                &session.view().raster,
                None,
                RasterFormat::Jpeg,
                session.doc(),
                &layout,
                &image,
                Some(&adornments),
                &overlays,
            )
            .map_err(CommandError::BadArgs)?;
            let page = mm_export::PdfImagePage {
                jpeg,
                width,
                height,
            };
            let bytes = mm_export::pdf_from_jpegs(&[page])
                .ok_or_else(|| CommandError::BadArgs("无法生成分支 PDF".into()))?;
            write_export(path, &bytes, overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": "pdf",
                "path": path.display().to_string(),
                "topics": layout.nodes.len(),
                "bytes": bytes.len(),
            }))
        }
        "docx" => {
            let (bytes, stats) =
                mm_export::docx(session.doc(), key).map_err(CommandError::BadArgs)?;
            write_export(path, &bytes, overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": "docx",
                "path": path.display().to_string(),
                "topics": stats.topics,
                "skippedTopics": stats.skipped_topics,
            }))
        }
        "xlsx" => {
            let (bytes, stats) =
                mm_export::xlsx(session.doc(), key).map_err(CommandError::BadArgs)?;
            write_export(path, &bytes, overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": "xlsx",
                "path": path.display().to_string(),
                "topics": stats.topics,
                "skippedTopics": stats.skipped_topics,
            }))
        }
        "pptx" => {
            // 分支演说序列：分支根为封面，其余逐主题一页。
            let pages = mm_export::pitch_pages_from(session.doc(), key, key);
            if pages.is_empty() {
                return Err(CommandError::BadArgs("分支没有可导出的演说页面".into()));
            }
            let (layout, _) =
                super::export_helpers::branch_layout_adornments(session, sheet_idx, key)?;
            let bytes = mm_export::pptx_pitch(&pages, &layout.background.to_hex())
                .map_err(CommandError::BadArgs)?;
            write_export(path, &bytes, overwrite)?;
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": "pptx",
                "path": path.display().to_string(),
                "slides": pages.len(),
                "topics": pages.len(),
            }))
        }
        "textbundle" | "textpack" => {
            // 分支 TextBundle/TextPack：Markdown 目录结构（无图片资源——分支渲染图不进包，
            // 与全图导出行为一致）。
            let title = session
                .doc()
                .topic(key)
                .map(|t| t.title_str().to_string())
                .unwrap_or_else(|| "分支".into());
            let result = mm_export::markdown(session.doc(), key);
            let md = format!("# {title}\n\n{}", result.text);
            if format == "textbundle" {
                write_textbundle_dir(path, &md, overwrite)?;
            } else {
                write_textpack_zip(path, &md, overwrite)?;
            }
            Ok(json!({
                "topic": id_of(session, key),
                "sheetIndex": sheet_idx,
                "format": format,
                "path": path.display().to_string(),
                "topics": result.topics,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "不支持的分支导出格式 {other}"
        ))),
    }
}

/// TextBundle 目录写入（text.md + info.json）。
fn write_textbundle_dir(path: &Path, markdown: &str, overwrite: bool) -> Result<(), CommandError> {
    if path.exists() {
        if !overwrite {
            return Err(CommandError::BadArgs(format!(
                "{} 已存在；确认覆盖请加 overwrite: true",
                path.display()
            )));
        }
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else {
            std::fs::remove_file(path)?;
        }
    }
    std::fs::create_dir_all(path)?;
    std::fs::write(path.join("text.md"), markdown)?;
    std::fs::write(
        path.join("info.json"),
        r#"{"type":"net.daringfireball.markdown","version":2,"transient":false}"#,
    )?;
    Ok(())
}

/// TextPack：textbundle 目录的 zip 打包（Stored，与 mm-export 的包内读法配套）。
fn write_textpack_zip(path: &Path, markdown: &str, overwrite: bool) -> Result<(), CommandError> {
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let files = [
        ("text.md".to_string(), markdown.as_bytes().to_vec()),
        (
            "info.json".to_string(),
            br#"{"type":"net.daringfireball.markdown","version":2,"transient":false}"#.to_vec(),
        ),
    ];
    let bytes = zip_stored(&files);
    write_export(path, &bytes, overwrite)
}

/// 最小 Stored zip 打包（本地文件头 + 中央目录），与 mm-export 的 zip_package 同源写法。
fn zip_stored(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4096);
    let mut central = Vec::with_capacity(1024);
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let name_bytes = name.as_bytes();
        // 本地文件头
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // Stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        // 中央目录
        central.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

// ---- 6. export.zone ----

pub(super) fn export_zone(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let zone_id =
        text(args, "zone").ok_or_else(|| CommandError::BadArgs("缺少 zone 参数".into()))?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    if path_str.trim().is_empty() {
        return Err(CommandError::BadArgs("导出路径不能为空".into()));
    }
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    let format = detect_zone_format(text(args, "format"), path)?;

    let zone = session.doc().sheets()[sheet_idx]
        .extra
        .get("zones")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|z| z.get("id").and_then(Value::as_str) == Some(zone_id))
        })
        .cloned()
        .ok_or_else(|| CommandError::BadArgs(format!("找不到专区 {zone_id}")))?;

    let title = zone
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("专区")
        .to_string();
    let zone_x = zone
        .pointer("/position/x")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let zone_y = zone
        .pointer("/position/y")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let zone_w = zone
        .pointer("/size/width")
        .and_then(Value::as_f64)
        .filter(|&w| w > 0.0)
        .unwrap_or(320.0);
    let zone_h = zone
        .pointer("/size/height")
        .and_then(Value::as_f64)
        .filter(|&h| h > 0.0)
        .unwrap_or(200.0);
    let item_count = zone
        .get("items")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let (layout, adornments) = super::export_helpers::layout_with_adornments(session, sheet_idx)?;
    // 专区范围（文件坐标，原点在中心主题锚点）→ 布局坐标矩形；
    // 换算假设未经原版确认（docs/observed 无专区坐标的逆向记录）。
    let zone_rect =
        super::export_helpers::zone_rect_in_layout(&layout, zone_x, zone_y, zone_w, zone_h)
            .ok_or_else(|| CommandError::Internal("画布无法排版".into()))?;

    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let overlays = super::export_helpers::export_overlays(session, sheet_idx, true);

    // 文档格式：PDF 用专区视口渲染图装单页；Office/Markdown 按 items 列表导出文档结构。
    if matches!(format, "pdf" | "docx" | "xlsx" | "pptx" | "markdown") {
        return export_zone_document(
            session,
            sheet_idx,
            zone_id,
            &title,
            &zone,
            format,
            path,
            overwrite,
            &layout,
            &adornments,
            &overlays,
            zone_rect,
        );
    }

    let (width, height) = match format {
        "svg" => {
            // 真正按专区视口裁切：SVG 画布正好是专区范围，区外内容被视口裁掉。
            let svg = mm_export::svg_zone(
                session.doc(),
                &layout,
                &image,
                Some(&adornments),
                &overlays,
                zone_rect,
            );
            write_export(path, svg.as_bytes(), overwrite)?;
            (
                zone_rect.w.ceil() as u32 + 16,
                zone_rect.h.ceil() as u32 + 16,
            )
        }
        "png" | "jpeg" => {
            let rf = if format == "png" {
                RasterFormat::Png
            } else {
                RasterFormat::Jpeg
            };
            let (bytes, w, h, _) = mm_export::rasterize_zone(
                rf,
                session.doc(),
                &layout,
                &image,
                Some(&adornments),
                &overlays,
                zone_rect,
            )
            .map_err(CommandError::BadArgs)?;
            write_export(path, &bytes, overwrite)?;
            (w, h)
        }
        other => {
            return Err(CommandError::BadArgs(format!(
                "不支持的专区导出格式 {other}"
            )));
        }
    };

    Ok(json!({
        "zone": zone_id,
        "title": title,
        "sheetIndex": sheet_idx,
        "format": format,
        "path": path.display().to_string(),
        "items": item_count,
        "width": width,
        "height": height,
    }))
}

// ---- 6b. export.svg ----

/// 专区文档格式导出：PDF 用专区视口渲染；Office/Markdown 按专区 items
/// 主题层级输出文档结构（items 之外的区级上下文不进文档，如实只含 items）。
#[allow(clippy::too_many_arguments)]
fn export_zone_document(
    session: &Session,
    sheet_idx: usize,
    zone_id: &str,
    title: &str,
    zone: &Value,
    format: &str,
    path: &Path,
    overwrite: bool,
    layout: &mm_layout::SheetLayout,
    adornments: &mm_export::Adornments,
    overlays: &mm_export::Overlays,
    zone_rect: mm_layout::Rect,
) -> Result<Value, CommandError> {
    let item_count = zone
        .get("items")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if format == "pdf" {
        let svg = mm_export::svg_zone(
            session.doc(),
            layout,
            &|name| session.package().entry_bytes(name).ok().flatten(),
            Some(adornments),
            overlays,
            zone_rect,
        );
        let (jpeg, width, height) =
            mm_export::svg_to_raster(&svg, RasterFormat::Jpeg).map_err(CommandError::BadArgs)?;
        let page = mm_export::PdfImagePage {
            jpeg,
            width,
            height,
        };
        let bytes = mm_export::pdf_from_jpegs(&[page])
            .ok_or_else(|| CommandError::BadArgs("无法生成专区 PDF".into()))?;
        write_export(path, &bytes, overwrite)?;
        return Ok(json!({
            "zone": zone_id,
            "title": title,
            "sheetIndex": sheet_idx,
            "format": "pdf",
            "path": path.display().to_string(),
            "items": item_count,
            "width": width,
            "height": height,
            "bytes": bytes.len(),
        }));
    }

    // Office/Markdown：按 items 顺序收集主题（含各自子树）。多 item 时 Office
    // 生成器以第一棵为输入，其余如实报告 truncatedItems——不虚构层级。
    let item_keys: Vec<TopicKey> = zone
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter_map(|id| session.doc().find(id))
                .collect()
        })
        .unwrap_or_default();
    if item_keys.is_empty() {
        return Err(CommandError::BadArgs(format!(
            "专区 {zone_id} 没有有效主题，无法导出文档"
        )));
    }
    if format == "markdown" {
        let mut md = format!("# {title}\n\n");
        let mut total = 0usize;
        for &key in &item_keys {
            let result = mm_export::markdown(session.doc(), key);
            total += result.topics;
            md.push_str(&result.text);
            md.push_str("\n");
        }
        write_export(path, md.as_bytes(), overwrite)?;
        return Ok(json!({
            "zone": zone_id,
            "title": title,
            "sheetIndex": sheet_idx,
            "format": "markdown",
            "path": path.display().to_string(),
            "items": item_count,
            "topics": total,
        }));
    }

    let root = item_keys[0];
    let truncated = item_keys.len().saturating_sub(1);
    match format {
        "docx" | "xlsx" => {
            let (bytes, stats) = match format {
                "docx" => mm_export::docx(session.doc(), root),
                _ => mm_export::xlsx(session.doc(), root),
            }
            .map_err(CommandError::BadArgs)?;
            write_export(path, &bytes, overwrite)?;
            Ok(json!({
                "zone": zone_id,
                "title": title,
                "sheetIndex": sheet_idx,
                "format": format,
                "path": path.display().to_string(),
                "items": item_count,
                "topics": stats.topics,
                "truncatedItems": truncated,
            }))
        }
        "pptx" => {
            let pages = mm_export::pitch_pages_from(session.doc(), root, root);
            if pages.is_empty() {
                return Err(CommandError::BadArgs("专区主题没有可导出的演说页面".into()));
            }
            let bytes = mm_export::pptx_pitch(&pages, &layout.background.to_hex())
                .map_err(CommandError::BadArgs)?;
            write_export(path, &bytes, overwrite)?;
            Ok(json!({
                "zone": zone_id,
                "title": title,
                "sheetIndex": sheet_idx,
                "format": "pptx",
                "path": path.display().to_string(),
                "items": item_count,
                "slides": pages.len(),
                "truncatedItems": truncated,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "不支持的专区文档格式 {other}"
        ))),
    }
}

/// `export.svg`：按 export.image.content 范围导出 SVG（当前画布/分支）。
/// allSheets 范围导出多文件 `<stem>-N.svg` 并返回 files 数组。
pub(super) fn export_svg(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return Err(CommandError::BadArgs(
            "export.svg 的路径要以 .svg 结尾".into(),
        ));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    let content = session
        .preference(IMAGE_CONTENT_KEY)
        .and_then(Value::as_str)
        .unwrap_or("currentSheet")
        .to_string();
    let sheet_idx = sheet(session, args)?;
    let branch = if content == "branch" {
        topic(session, args, "topic")?.or_else(|| session.branch_root(sheet_idx))
    } else {
        None
    };

    let targets: Vec<usize> = if content == "allSheets" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![sheet_idx]
    };
    let mut files = Vec::new();
    for (n, &idx) in targets.iter().enumerate() {
        let (layout, adornments) = match branch {
            Some(k) if idx == sheet_idx => {
                super::export_helpers::branch_layout_adornments(session, idx, k)?
            }
            _ => super::export_helpers::layout_with_adornments(session, idx)?,
        };
        let image =
            |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
        let overlays = super::export_helpers::export_overlays(session, idx, false);
        let svg = mm_export::svg_full(session.doc(), &layout, &image, Some(&adornments), &overlays);
        let target = if targets.len() > 1 {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sheet");
            path.with_file_name(format!("{stem}-{}.svg", n + 1))
        } else {
            path.to_path_buf()
        };
        write_export(&target, svg.as_bytes(), overwrite)?;
        files.push(json!({
            "path": target.display().to_string(),
            "sheetIndex": idx,
            "width": layout.bounds.w,
            "height": layout.bounds.h,
            "topics": layout.nodes.len(),
            "renderedRelationships": adornments.rendered_relationships,
            "skippedRelationships": adornments.skipped_relationships,
        }));
    }
    Ok(json!({
        "path": if targets.len() > 1 { Value::Null } else { json!(path_str) },
        "files": files,
        "content": content,
        "branch": branch.map(|k| id_of(session, k)),
    }))
}

// ---- 7. export.copyAsImage ----

pub(super) fn copy_as_image(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let format = match text(args, "format").unwrap_or("png") {
        f @ ("png" | "svg") => f,
        other => {
            return Err(CommandError::BadArgs(format!(
                "format 应为 png 或 svg，收到 {other}"
            )));
        }
    };
    let branch_key = topic(session, args, "topic")?;
    let sheet_idx = match branch_key {
        Some(k) => session
            .doc()
            .sheet_of(k)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?,
        None => sheet(session, args)?,
    };
    let layout = match branch_key {
        Some(k) => layout_branch(
            session.doc(),
            sheet_idx,
            Some(k),
            &EstimateMeasurer,
            &Metrics::default(),
        ),
        None => layout_sheet(
            session.doc(),
            sheet_idx,
            &EstimateMeasurer,
            &Metrics::default(),
        ),
    }
    .ok_or_else(|| CommandError::Internal("画布无法排版".into()))?;

    let adornments = match branch_key {
        Some(k) => super::export_helpers::branch_layout_adornments(session, sheet_idx, k)?.1,
        None => super::export_helpers::layout_with_adornments(session, sheet_idx)?.1,
    };
    let overlays = super::export_helpers::export_overlays(session, sheet_idx, false);
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };

    let (width, height, byte_len, data_url, png_bytes) = if format == "svg" {
        let svg = mm_export::svg_full(session.doc(), &layout, &image, Some(&adornments), &overlays);
        let encoded = encode_base64(svg.as_bytes());
        (
            layout.bounds.w.ceil() as u32,
            layout.bounds.h.ceil() as u32,
            svg.len(),
            format!("data:image/svg+xml;base64,{encoded}"),
            None,
        )
    } else {
        let (bytes, w, h, _) = mm_export::rasterize_full(
            &session.view().raster,
            None,
            RasterFormat::Png,
            session.doc(),
            &layout,
            &image,
            Some(&adornments),
            &overlays,
        )
        .map_err(CommandError::BadArgs)?;
        let encoded = encode_base64(&bytes);
        (
            w,
            h,
            bytes.len(),
            format!("data:image/png;base64,{encoded}"),
            Some(bytes),
        )
    };

    // 系统剪贴板写入：`clipboard: true` 时尝试（macOS 经 osascript 写 PNG）。
    // SVG 没有原生剪贴板类型，写 PNG 版本。成败与原因如实回报，不假装成功。
    let clipboard = if flag(args, "clipboard") == Some(true) {
        write_image_clipboard(
            png_bytes.as_deref(),
            format,
            session,
            sheet_idx,
            branch_key,
            &layout,
            &adornments,
            &overlays,
        )
    } else {
        json!({ "requested": false })
    };

    Ok(json!({
        "format": format,
        "sheetIndex": sheet_idx,
        "topic": branch_key.map(|k| id_of(session, k)),
        "width": width,
        "height": height,
        "bytes": byte_len,
        "dataUrl": data_url,
        "clipboard": clipboard,
    }))
}

/// 把 PNG 字节写进系统剪贴板。返回如实状态对象：
/// `{ requested, written, note? }`。失败不报错——剪贴板不是引擎职责，
/// 但失败原因必须写清楚。svg 格式时先渲染 PNG 版本再写。
#[allow(clippy::too_many_arguments)]
fn write_image_clipboard(
    png_bytes: Option<&[u8]>,
    format: &str,
    session: &Session,
    sheet_idx: usize,
    branch_key: Option<TopicKey>,
    layout: &mm_layout::SheetLayout,
    adornments: &mm_export::Adornments,
    overlays: &mm_export::Overlays,
) -> Value {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (
            png_bytes, format, session, sheet_idx, branch_key, layout, adornments, overlays,
        );
        return json!({
            "requested": true,
            "written": false,
            "note": "当前平台未实现图片剪贴板（macOS 经 osascript 写入）",
        });
    }
    #[cfg(target_os = "macos")]
    {
        // SVG 请求时先栅格化一个 PNG 版本。
        let owned;
        let bytes: &[u8] = match png_bytes {
            Some(b) => b,
            None => {
                let image = |name: &str| -> Option<Vec<u8>> {
                    session.package().entry_bytes(name).ok().flatten()
                };
                match mm_export::rasterize_full(
                    &session.view().raster,
                    None,
                    RasterFormat::Png,
                    session.doc(),
                    layout,
                    &image,
                    Some(adornments),
                    overlays,
                ) {
                    Ok((b, _, _, _)) => {
                        owned = b;
                        &owned
                    }
                    Err(e) => {
                        return json!({
                            "requested": true,
                            "written": false,
                            "note": format!("无法栅格化 PNG 版本：{e}"),
                        });
                    }
                }
            }
        };
        // osascript 写 PNG 数据：先落临时文件，再 set clipboard to (read ... as «class PNGf»)。
        let dir = std::env::temp_dir().join(format!("mm-clip-{}", std::process::id()));
        if std::fs::create_dir_all(&dir).is_err() {
            return json!({ "requested": true, "written": false, "note": "无法创建临时目录" });
        }
        let file = dir.join("clipboard.png");
        if std::fs::write(&file, bytes).is_err() {
            return json!({ "requested": true, "written": false, "note": "无法写临时文件" });
        }
        let script = format!(
            "set the clipboard to (read (POSIX file \"{}\") as «class PNGf»)",
            file.display()
        );
        let result = std::process::Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output();
        let _ = std::fs::remove_file(&file);
        match result {
            Ok(out) if out.status.success() => json!({
                "requested": true,
                "written": true,
                "note": Value::Null,
            }),
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                json!({
                    "requested": true,
                    "written": false,
                    "note": format!("osascript 失败：{stderr}"),
                })
            }
            Err(e) => json!({
                "requested": true,
                "written": false,
                "note": format!("无法执行 osascript：{e}"),
            }),
        }
    }
}

// ---- 8. edit.spellCheck ----

const COMMON_TYPOS: &[(&str, &str)] = &[
    ("teh", "the"),
    ("recieve", "receive"),
    ("seperate", "separate"),
    ("occured", "occurred"),
    ("untill", "until"),
    ("definately", "definitely"),
    ("wierd", "weird"),
    ("acheive", "achieve"),
    ("beleive", "believe"),
    ("calender", "calendar"),
    ("commitee", "committee"),
    ("enviroment", "environment"),
    ("goverment", "government"),
    ("independant", "independent"),
    ("managment", "management"),
    ("neccessary", "necessary"),
    ("occurence", "occurrence"),
    ("publically", "publicly"),
    ("recomend", "recommend"),
    ("refered", "referred"),
    ("succesful", "successful"),
    ("tommorow", "tomorrow"),
];

pub(super) fn spell_check(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let target_topic = topic(session, args, "topic")?;
    let sheet_idx = match target_topic {
        Some(k) => session
            .doc()
            .sheet_of(k)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?,
        None => sheet(session, args)?,
    };
    let auto_fix = flag(args, "fix") == Some(true);
    let keys: Vec<TopicKey> = match target_topic {
        Some(k) => vec![k],
        None => {
            let root = session.doc().sheets()[sheet_idx].root;
            session.doc().walk(root).collect()
        }
    };

    let mut issues = Vec::new();
    let mut updates: Vec<(TopicKey, String)> = Vec::new();

    for key in keys {
        let Some(node) = session.doc().topic(key) else {
            continue;
        };
        let title = node.title_str().to_string();
        let topic_id = node.id.clone();
        let (found, fixed) = check_and_fix_text(&title);
        for issue in found {
            issues.push(json!({
                "topic": topic_id,
                "word": issue.word,
                "suggestion": issue.suggestion,
                "reason": issue.reason,
            }));
        }
        if auto_fix && fixed != title {
            updates.push((key, fixed));
        }
    }

    let fixed_count = updates.len();
    for (key, new_title) in updates {
        session.apply(Op::SetTitle {
            topic: key,
            title: Some(new_title),
        })?;
    }

    Ok(json!({
        "sheetIndex": sheet_idx,
        "issueCount": issues.len(),
        "fixed": fixed_count,
        "issues": issues,
    }))
}

struct SpellIssue {
    word: String,
    suggestion: String,
    reason: &'static str,
}

fn check_and_fix_text(input: &str) -> (Vec<SpellIssue>, String) {
    let mut issues = Vec::new();
    let mut out_tokens = Vec::new();
    let mut prev_lower: Option<String> = None;

    for raw in input.split_whitespace() {
        let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
        let lower = trimmed.to_ascii_lowercase();

        if let Some(prev) = &prev_lower
            && !lower.is_empty()
            && *prev == lower
        {
            issues.push(SpellIssue {
                word: raw.to_string(),
                suggestion: String::new(),
                reason: "repeatedWord",
            });
            continue;
        }

        if let Some((_, replacement)) = COMMON_TYPOS.iter().find(|(typo, _)| *typo == lower) {
            let cased = match_case(trimmed, replacement);
            let replaced = raw.replacen(trimmed, &cased, 1);
            issues.push(SpellIssue {
                word: trimmed.to_string(),
                suggestion: cased,
                reason: "misspelling",
            });
            out_tokens.push(replaced);
        } else {
            out_tokens.push(raw.to_string());
        }
        prev_lower = if lower.is_empty() { None } else { Some(lower) };
    }

    (issues, out_tokens.join(" "))
}

fn match_case(original: &str, replacement: &str) -> String {
    if original.chars().all(|c| c.is_uppercase()) && original.len() > 1 {
        replacement.to_uppercase()
    } else if original.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = replacement.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    } else {
        replacement.to_string()
    }
}

// ---- 9. edit.dictation ----

pub(super) fn dictation(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let spoken = text(args, "text")
        .ok_or_else(|| CommandError::BadArgs("缺少听写文本 text".into()))?
        .trim();
    if spoken.is_empty() {
        return Err(CommandError::BadArgs("听写文本不能为空".into()));
    }
    let mode = text(args, "mode").unwrap_or("append");

    match mode {
        "append" => {
            let current = session
                .doc()
                .topic(key)
                .map(|t| t.title_str().to_string())
                .unwrap_or_default();
            let updated = if current.trim().is_empty() {
                spoken.to_string()
            } else {
                format!("{current} {spoken}")
            };
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(updated.clone()),
            })?;
            Ok(json!({
                "topic": id_of(session, key),
                "mode": "append",
                "text": updated,
            }))
        }
        "replace" => {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(spoken.to_string()),
            })?;
            Ok(json!({
                "topic": id_of(session, key),
                "mode": "replace",
                "text": spoken,
            }))
        }
        "child" => {
            let len = session.doc().topic(key).map_or(0, |t| t.children().len());
            let (child_key, child_id) = session.new_topic(spoken.to_string())?;
            session.apply(Op::Attach {
                topic: child_key,
                parent: key,
                index: len,
            })?;
            Ok(json!({
                "topic": id_of(session, key),
                "created": child_id,
                "mode": "child",
                "text": spoken,
            }))
        }
        "note" => {
            let existing = session
                .doc()
                .topic(key)
                .and_then(|t| t.extra.get("notes"))
                .and_then(|n| n.pointer("/plain/content"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let updated = if existing.trim().is_empty() {
                spoken.to_string()
            } else {
                format!("{existing}\n{spoken}")
            };
            session.apply(Op::SetTopicField {
                topic: key,
                key: "notes".into(),
                value: Some(json!({ "plain": { "content": updated } })),
                position: None,
            })?;
            Ok(json!({
                "topic": id_of(session, key),
                "mode": "note",
                "text": updated,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "mode 应为 append、replace、child 或 note，收到 {other}"
        ))),
    }
}

// ---- 10. edit.writingTools ----

pub(super) fn writing_tools(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mode = text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
    let target = text(args, "target").unwrap_or("title");
    if target != "title" && target != "note" {
        return Err(CommandError::BadArgs(format!(
            "target 应为 title 或 note，收到 {target}"
        )));
    }

    let original = if target == "title" {
        session
            .doc()
            .topic(key)
            .map(|t| t.title_str().to_string())
            .unwrap_or_default()
    } else {
        session
            .doc()
            .topic(key)
            .and_then(|t| t.extra.get("notes"))
            .and_then(|n| n.pointer("/plain/content"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };

    let transformed = apply_writing_tool(&original, mode)?;
    let changed = transformed != original;

    if changed {
        if target == "title" {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(transformed.clone()),
            })?;
        } else {
            session.apply(Op::SetTopicField {
                topic: key,
                key: "notes".into(),
                value: Some(json!({ "plain": { "content": transformed } })),
                position: None,
            })?;
        }
    }

    Ok(json!({
        "topic": id_of(session, key),
        "target": target,
        "mode": mode,
        "changed": changed,
        "text": transformed,
    }))
}

fn apply_writing_tool(input: &str, mode: &str) -> Result<String, CommandError> {
    match mode {
        "proofread" => {
            let (_, fixed) = check_and_fix_text(input);
            Ok(fixed)
        }
        "concise" => {
            let trimmed = input.split_whitespace().collect::<Vec<_>>().join(" ");
            let filler = ["very ", "really ", "actually ", "basically ", "just "];
            let mut out = trimmed;
            for word in filler {
                out = out.replace(word, "");
            }
            Ok(out.trim().to_string())
        }
        "titleCase" => {
            let words: Vec<String> = input
                .split_whitespace()
                .map(|w| {
                    let mut chars = w.chars();
                    match chars.next() {
                        Some(first) => {
                            first.to_uppercase().collect::<String>()
                                + &chars.as_str().to_lowercase()
                        }
                        None => String::new(),
                    }
                })
                .collect();
            Ok(words.join(" "))
        }
        "upper" => Ok(input.to_uppercase()),
        "lower" => Ok(input.to_lowercase()),
        "bullets" => {
            let lines: Vec<String> = input
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| {
                    if l.starts_with("- ") || l.starts_with("* ") {
                        l.to_string()
                    } else {
                        format!("- {l}")
                    }
                })
                .collect();
            Ok(lines.join("\n"))
        }
        "trim" => Ok(input.split_whitespace().collect::<Vec<_>>().join(" ")),
        other => Err(CommandError::BadArgs(format!(
            "未知写作工具模式 {other}，支持 proofread/concise/titleCase/upper/lower/bullets/trim"
        ))),
    }
}

// ---- 内部辅助 ----

fn render_branch_to_path(
    session: &Session,
    sheet_idx: usize,
    branch_key: TopicKey,
    path: &Path,
    format: &str,
    overwrite: bool,
) -> Result<(u32, u32, usize), CommandError> {
    let (layout, adornments) =
        super::export_helpers::branch_layout_adornments(session, sheet_idx, branch_key)?;
    let topics = layout.nodes.len();
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let overlays = super::export_helpers::export_overlays(session, sheet_idx, true);
    if format == "svg" {
        let svg = mm_export::svg_full(session.doc(), &layout, &image, Some(&adornments), &overlays);
        write_export(path, svg.as_bytes(), overwrite)?;
        return Ok((
            layout.bounds.w.ceil() as u32,
            layout.bounds.h.ceil() as u32,
            topics,
        ));
    }
    let rf = if format == "png" {
        RasterFormat::Png
    } else {
        RasterFormat::Jpeg
    };
    let (bytes, w, h, _) = mm_export::rasterize_full(
        &session.view().raster,
        None,
        rf,
        session.doc(),
        &layout,
        &image,
        Some(&adornments),
        &overlays,
    )
    .map_err(CommandError::BadArgs)?;
    write_export(path, &bytes, overwrite)?;
    Ok((w, h, topics))
}

fn detect_branch_format<'a>(
    explicit: Option<&'a str>,
    path: &Path,
) -> Result<&'a str, CommandError> {
    if let Some(fmt) = explicit {
        return match fmt {
            "png" | "jpeg" | "jpg" | "svg" | "markdown" | "md" | "opml" | "pdf" | "docx"
            | "xlsx" | "pptx" | "textbundle" | "textpack" => Ok(match fmt {
                "jpg" => "jpeg",
                "md" => "markdown",
                other => other,
            }),
            other => Err(CommandError::BadArgs(format!(
                "不支持的分支导出格式 {other}"
            ))),
        };
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => Ok("png"),
        "jpg" | "jpeg" => Ok("jpeg"),
        "svg" => Ok("svg"),
        "md" | "markdown" => Ok("markdown"),
        "opml" => Ok("opml"),
        "pdf" => Ok("pdf"),
        "docx" => Ok("docx"),
        "xlsx" => Ok("xlsx"),
        "pptx" => Ok("pptx"),
        "textbundle" => Ok("textbundle"),
        "textpack" => Ok("textpack"),
        _ => Ok("png"),
    }
}

fn detect_image_format<'a>(
    explicit: Option<&'a str>,
    path: &Path,
) -> Result<&'a str, CommandError> {
    if let Some(fmt) = explicit {
        return match fmt {
            "png" | "jpeg" | "jpg" | "svg" => Ok(if fmt == "jpg" { "jpeg" } else { fmt }),
            other => Err(CommandError::BadArgs(format!(
                "不支持的图片导出格式 {other}"
            ))),
        };
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "svg" => Ok("svg"),
        "jpg" | "jpeg" => Ok("jpeg"),
        _ => Ok("png"),
    }
}

/// 专区导出格式检测：图片格式之外补 PDF 与 Office 文档（docx/xlsx/pptx）。
fn detect_zone_format<'a>(explicit: Option<&'a str>, path: &Path) -> Result<&'a str, CommandError> {
    if let Some(fmt) = explicit {
        return match fmt {
            "png" | "jpeg" | "jpg" | "svg" | "pdf" | "docx" | "xlsx" | "pptx" | "markdown"
            | "md" => Ok(match fmt {
                "jpg" => "jpeg",
                "md" => "markdown",
                other => other,
            }),
            other => Err(CommandError::BadArgs(format!(
                "不支持的专区导出格式 {other}"
            ))),
        };
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "svg" => Ok("svg"),
        "jpg" | "jpeg" => Ok("jpeg"),
        "pdf" => Ok("pdf"),
        "docx" => Ok("docx"),
        "xlsx" => Ok("xlsx"),
        "pptx" => Ok("pptx"),
        "md" | "markdown" => Ok("markdown"),
        _ => Ok("png"),
    }
}

fn sanitize_filename(raw: &str, fallback_index: usize) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        format!("branch-{fallback_index}")
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn crop_svg_viewbox(svg: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    let Some(start) = svg.find("viewBox=\"") else {
        return svg.to_string();
    };
    let rest = &svg[start + 9..];
    let Some(end) = rest.find('"') else {
        return svg.to_string();
    };
    let mut out = String::with_capacity(svg.len() + 32);
    out.push_str(&svg[..start + 9]);
    out.push_str(&format!("{x:.1} {y:.1} {w:.1} {h:.1}"));
    out.push_str(&rest[end..]);
    out
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
