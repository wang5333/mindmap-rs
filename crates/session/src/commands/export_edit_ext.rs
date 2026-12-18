//! 导出扩展与文本编辑工具命令：图片导出内容/品牌/按主分支拆分/去水印、
//! 分支导出、专区导出、复制为图片、拼写检查、听写与写作工具。

use super::{Args, flag, id_of, required_topic, sheet, text, topic, write_export};
use crate::{CommandError, Session};
use mm_export::{RasterFormat, svg_with_images};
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
        other => Err(CommandError::BadArgs(format!(
            "不支持的分支导出格式 {other}"
        ))),
    }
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
    let format = detect_image_format(text(args, "format"), path)?;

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

    let layout = layout_sheet(
        session.doc(),
        sheet_idx,
        &EstimateMeasurer,
        &Metrics::default(),
    )
    .ok_or_else(|| CommandError::Internal("画布无法排版".into()))?;

    let (width, height) = match format {
        "svg" => {
            let package = session.package();
            let raw_svg = svg_with_images(session.doc(), &layout, &|entry| {
                package.entry_bytes(entry).ok().flatten()
            });
            let cropped = crop_svg_viewbox(&raw_svg, zone_x, zone_y, zone_w, zone_h);
            write_export(path, cropped.as_bytes(), overwrite)?;
            (zone_w.round() as u32, zone_h.round() as u32)
        }
        "png" | "jpeg" => {
            let rf = if format == "png" {
                RasterFormat::Png
            } else {
                RasterFormat::Jpeg
            };
            let image = |name: &str| -> Option<Vec<u8>> {
                session.package().entry_bytes(name).ok().flatten()
            };
            let (bytes, w, h, _) = mm_export::rasterize(
                &session.view().raster,
                None,
                rf,
                session.doc(),
                &layout,
                &image,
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

    let (width, height, byte_len, data_url) = if format == "svg" {
        let package = session.package();
        let svg = svg_with_images(session.doc(), &layout, &|entry| {
            package.entry_bytes(entry).ok().flatten()
        });
        let encoded = encode_base64(svg.as_bytes());
        (
            layout.bounds.w.ceil() as u32,
            layout.bounds.h.ceil() as u32,
            svg.len(),
            format!("data:image/svg+xml;base64,{encoded}"),
        )
    } else {
        let image =
            |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
        let (bytes, w, h, _) = mm_export::rasterize(
            &session.view().raster,
            None,
            RasterFormat::Png,
            session.doc(),
            &layout,
            &image,
        )
        .map_err(CommandError::BadArgs)?;
        let encoded = encode_base64(&bytes);
        (
            w,
            h,
            bytes.len(),
            format!("data:image/png;base64,{encoded}"),
        )
    };

    Ok(json!({
        "format": format,
        "sheetIndex": sheet_idx,
        "topic": branch_key.map(|k| id_of(session, k)),
        "width": width,
        "height": height,
        "bytes": byte_len,
        "dataUrl": data_url,
    }))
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
    let layout = layout_branch(
        session.doc(),
        sheet_idx,
        Some(branch_key),
        &EstimateMeasurer,
        &Metrics::default(),
    )
    .ok_or_else(|| CommandError::Internal("分支无法排版".into()))?;
    let topics = layout.nodes.len();
    if format == "svg" {
        let package = session.package();
        let svg = svg_with_images(session.doc(), &layout, &|entry| {
            package.entry_bytes(entry).ok().flatten()
        });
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
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let (bytes, w, h, _) = mm_export::rasterize(
        &session.view().raster,
        None,
        rf,
        session.doc(),
        &layout,
        &image,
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
            "png" | "jpeg" | "jpg" | "svg" | "markdown" | "md" | "opml" => Ok(match fmt {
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
