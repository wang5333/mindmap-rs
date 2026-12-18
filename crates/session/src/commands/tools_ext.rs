//! 实用工具与演说/甘特图导出扩展：修改图片、网页视频、大纲元素插入、
//! 演说者视图/预览/视频导出、甘特图图片导出、Map Shot、合并文件、隐私打码。

use super::{
    Args,
    fields::{Owner, set_extension, set_field},
    flag, id_of, index, required_topic, sheet, text, topic, write_export,
};
use crate::{CommandError, Session};
use mm_export::{GanttTask, RasterFormat, render_gantt_svg, svg_to_raster, svg_with_images};
use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};
use std::path::Path;

const PRESENTER_VIEW_KEY: &str = "pitchPresenterView";

// ---- 1. image.change ----

pub(super) fn image_change(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let existing = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("image"))
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| CommandError::BadArgs("该主题没有可修改的图片".into()))?;
    if existing.get("isMathJaxImage").and_then(Value::as_bool) == Some(true) {
        return Err(CommandError::BadArgs(
            "不能用 image.change 修改公式渲染图".into(),
        ));
    }

    let (new_src, entry_path, embedded) = match (text(args, "path"), text(args, "src")) {
        (Some(p), _) => {
            let path = Path::new(p);
            let meta = std::fs::metadata(path)
                .map_err(|_| CommandError::BadArgs(format!("新图片文件不存在：{p}")))?;
            if !meta.is_file() {
                return Err(CommandError::BadArgs(format!("新图片路径不是文件：{p}")));
            }
            let bytes = std::fs::read(path)?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "image.png".into());
            let (entry, uri) = session.stage_resource(bytes, Some(&name));
            (uri, Some(entry), true)
        }
        (None, Some(s)) if !s.trim().is_empty() => (s.trim().to_string(), None, false),
        _ => {
            return Err(CommandError::BadArgs("必须提供新图片 path 或 src".into()));
        }
    };

    let mut next = existing;
    next.insert("src".into(), json!(new_src));
    next.remove("stickerId");
    next.remove("illustrationId");
    if let Some(w) = args.get("width").and_then(Value::as_u64) {
        next.insert("width".into(), json!(w));
    }
    if let Some(h) = args.get("height").and_then(Value::as_u64) {
        next.insert("height".into(), json!(h));
    }

    set_field(
        session,
        Owner::Topic(key),
        "image",
        Some(Value::Object(next.clone())),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "src": new_src,
        "entry": entry_path,
        "embedded": embedded,
        "image": next,
    }))
}

// ---- 2. insert.webVideo ----

pub(super) fn insert_web_video(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let url = text(args, "url")
        .ok_or_else(|| CommandError::BadArgs("缺少视频网址 url".into()))?
        .trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(CommandError::BadArgs(
            "视频网址必须以 http:// 或 https:// 开头".into(),
        ));
    }

    let lower = url.to_ascii_lowercase();
    let provider = if lower.contains("youtube.com") || lower.contains("youtu.be") {
        "youtube"
    } else if lower.contains("vimeo.com") {
        "vimeo"
    } else if lower.contains("bilibili.com") {
        "bilibili"
    } else {
        "web"
    };
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(560);
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(315);
    let autoplay = flag(args, "autoplay").unwrap_or(false);
    let thumbnail = text(args, "thumbnail").map(str::to_string);

    set_field(session, Owner::Topic(key), "href", Some(json!(url)))?;
    let mut preview = Map::new();
    preview.insert("mode".into(), json!("video"));
    preview.insert("provider".into(), json!(provider));
    preview.insert("embedWidth".into(), json!(width));
    preview.insert("embedHeight".into(), json!(height));
    preview.insert("autoplay".into(), json!(autoplay));
    if let Some(thumb) = &thumbnail {
        preview.insert("thumbnail".into(), json!(thumb));
    }
    set_field(
        session,
        Owner::Topic(key),
        "linkPreview",
        Some(Value::Object(preview)),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "url": url,
        "provider": provider,
        "width": width,
        "height": height,
        "autoplay": autoplay,
        "thumbnail": thumbnail,
    }))
}

// ---- 3. outline.insertElements ----

pub(super) fn outline_insert_elements(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let kind =
        text(args, "kind").ok_or_else(|| CommandError::BadArgs("缺少元素类型 kind".into()))?;
    let value = text(args, "value").unwrap_or_default().trim();

    match kind {
        "note" => {
            if value.is_empty() {
                return Err(CommandError::BadArgs("note 需要非空 value".into()));
            }
            set_field(
                session,
                Owner::Topic(key),
                "notes",
                Some(json!({ "plain": { "content": value } })),
            )?;
        }
        "label" => {
            if value.is_empty() {
                return Err(CommandError::BadArgs("label 需要非空 value".into()));
            }
            let mut labels = session
                .doc()
                .topic(key)
                .and_then(|t| t.extra.get("labels"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !labels.iter().any(|l| l.as_str() == Some(value)) {
                labels.push(json!(value));
                set_field(
                    session,
                    Owner::Topic(key),
                    "labels",
                    Some(Value::Array(labels)),
                )?;
            }
        }
        "todo" | "task" => {
            let mut task = Map::new();
            task.insert("status".into(), json!("todo"));
            if kind == "task" {
                task.insert("progress".into(), json!(0.0));
            }
            set_extension(
                session,
                Owner::Topic(key),
                "org.xmind.ui.task",
                Some(Value::Object(task)),
            )?;
        }
        "webLink" => {
            if !(value.starts_with("http://") || value.starts_with("https://")) {
                return Err(CommandError::BadArgs(
                    "webLink 需要 http:// 或 https:// 网址".into(),
                ));
            }
            set_field(session, Owner::Topic(key), "href", Some(json!(value)))?;
        }
        "topicLink" => {
            if session.doc().find(value).is_none() {
                return Err(CommandError::BadArgs(format!("目标主题不存在：{value}")));
            }
            set_field(
                session,
                Owner::Topic(key),
                "href",
                Some(json!(format!("xmind:#{value}"))),
            )?;
        }
        "attachment" => {
            if value.is_empty() {
                return Err(CommandError::BadArgs("attachment 需要文件名 value".into()));
            }
            let href = format!("xap:resources/{}_{value}", session.fresh_id());
            set_field(session, Owner::Topic(key), "href", Some(json!(href)))?;
        }
        "audioNote" => {
            let res = format!("xap:resources/{}_audio.m4a", session.fresh_id());
            set_extension(
                session,
                Owner::Topic(key),
                "org.xmind.ui.audionotes",
                Some(json!([{ "name": "audio-note", "resource": res, "title": value }])),
            )?;
        }
        "marker" => {
            if value.is_empty() {
                return Err(CommandError::BadArgs("marker 需要标记 ID value".into()));
            }
            let mut markers = session
                .doc()
                .topic(key)
                .and_then(|t| t.extra.get("markers"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !markers
                .iter()
                .any(|m| m.get("markerId").and_then(Value::as_str) == Some(value))
            {
                markers.push(json!({ "markerId": value }));
                set_field(
                    session,
                    Owner::Topic(key),
                    "markers",
                    Some(Value::Array(markers)),
                )?;
            }
        }
        "image" => {
            if value.is_empty() {
                return Err(CommandError::BadArgs("image 需要图片地址 value".into()));
            }
            set_field(
                session,
                Owner::Topic(key),
                "image",
                Some(json!({ "src": value })),
            )?;
        }
        "equation" => {
            if value.is_empty() {
                return Err(CommandError::BadArgs(
                    "equation 需要 LaTeX 内容 value".into(),
                ));
            }
            set_extension(
                session,
                Owner::Topic(key),
                "org.xmind.ui.mathjax",
                Some(json!({ "latex": value })),
            )?;
        }
        other => {
            return Err(CommandError::BadArgs(format!(
                "不支持的大纲元素类型 {other}"
            )));
        }
    }

    Ok(json!({
        "topic": id_of(session, key),
        "kind": kind,
        "value": value,
    }))
}

// ---- 4. pitch.presenterView ----

pub(super) fn pitch_presenter_view(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let prev = session
        .preference(PRESENTER_VIEW_KEY)
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!prev);
    let sheet_idx = sheet(session, args)?;

    let slides = collect_pitch_slides(session, sheet_idx);
    let current_index = index(args, "slide")
        .or_else(|| session.view.pitch.as_ref().map(|p| p.index))
        .unwrap_or(0)
        .min(slides.len().saturating_sub(1));

    session.set_preference(PRESENTER_VIEW_KEY, json!(enabled))?;
    let current = slides.get(current_index).cloned();
    let next = slides.get(current_index + 1).cloned();

    Ok(json!({
        "enabled": enabled,
        "sheetIndex": sheet_idx,
        "slideIndex": current_index,
        "totalSlides": slides.len(),
        "current": current,
        "next": next,
    }))
}

// ---- 5. pitch.preview ----

pub(super) fn pitch_preview(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let slides = collect_pitch_slides(session, sheet_idx);
    let limit = index(args, "limit").unwrap_or(slides.len());
    let shown: Vec<Value> = slides.into_iter().take(limit).collect();

    Ok(json!({
        "sheetIndex": sheet_idx,
        "theme": session.view.pitch_options.theme,
        "aspectRatio": session.view.pitch_options.aspect_ratio,
        "delivery": session.view.pitch_options.delivery,
        "count": shown.len(),
        "slides": shown,
    }))
}

// ---- 6. pitch.video ----

pub(super) fn pitch_video(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少输出路径 path".into()))?;
    if path_str.trim().is_empty() {
        return Err(CommandError::BadArgs("输出路径不能为空".into()));
    }
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    let sheet_idx = sheet(session, args)?;
    let seconds_per_slide = index(args, "secondsPerSlide").unwrap_or(4);
    if !(1..=60).contains(&seconds_per_slide) {
        return Err(CommandError::BadArgs(
            "secondsPerSlide 必须在 1 到 60 之间".into(),
        ));
    }
    let fps = index(args, "fps").unwrap_or(30);
    if !(1..=60).contains(&fps) {
        return Err(CommandError::BadArgs("fps 必须在 1 到 60 之间".into()));
    }

    let slides = collect_pitch_slides(session, sheet_idx);
    let total_seconds = slides.len() * seconds_per_slide;
    let payload = json!({
        "format": "mindmap-pitch-video-storyboard-v1",
        "sheetIndex": sheet_idx,
        "fps": fps,
        "secondsPerSlide": seconds_per_slide,
        "totalSeconds": total_seconds,
        "theme": session.view.pitch_options.theme,
        "aspectRatio": session.view.pitch_options.aspect_ratio,
        "slides": slides,
    });
    let bytes =
        serde_json::to_vec_pretty(&payload).map_err(|e| CommandError::Internal(e.to_string()))?;
    write_export(path, &bytes, overwrite)?;

    Ok(json!({
        "path": path.display().to_string(),
        "sheetIndex": sheet_idx,
        "slides": slides.len(),
        "fps": fps,
        "totalSeconds": total_seconds,
        "bytes": bytes.len(),
    }))
}

// ---- 7. gantt.exportImage ----

pub(super) fn gantt_export_image(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少输出路径 path".into()))?;
    if path_str.trim().is_empty() {
        return Err(CommandError::BadArgs("输出路径不能为空".into()));
    }
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    let sheet_idx = sheet(session, args)?;
    let fmt = match text(args, "format") {
        Some(f @ ("png" | "jpeg" | "svg")) => f,
        Some("jpg") => "jpeg",
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "format 应为 png、jpeg 或 svg，收到 {other}"
            )));
        }
        None => match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("svg") => "svg",
            Some("jpg" | "jpeg") => "jpeg",
            _ => "png",
        },
    };

    let sheet_obj = &session.doc().sheets()[sheet_idx];
    let sheet_title = sheet_obj.title.as_deref().unwrap_or("画布");
    let tasks = collect_gantt_tasks(session, sheet_idx);
    let (svg, svg_w, svg_h) = render_gantt_svg(sheet_title, &tasks);

    let (width, height, bytes_len) = if fmt == "svg" {
        write_export(path, svg.as_bytes(), overwrite)?;
        (svg_w, svg_h, svg.len())
    } else {
        let rf = if fmt == "png" {
            RasterFormat::Png
        } else {
            RasterFormat::Jpeg
        };
        let (bytes, w, h) = svg_to_raster(&svg, rf).map_err(CommandError::BadArgs)?;
        write_export(path, &bytes, overwrite)?;
        (w, h, bytes.len())
    };

    Ok(json!({
        "path": path.display().to_string(),
        "sheetIndex": sheet_idx,
        "format": fmt,
        "tasks": tasks.len(),
        "width": width,
        "height": height,
        "bytes": bytes_len,
    }))
}

pub(super) fn collect_gantt_tasks(session: &Session, sheet_idx: usize) -> Vec<GanttTask> {
    let doc = session.doc();
    let root = doc.sheets()[sheet_idx].root;
    let mut tasks = Vec::new();
    let mut stack = vec![(root, 0usize)];
    while let Some((key, depth)) = stack.pop() {
        let Some(node) = doc.topic(key) else {
            continue;
        };
        for &child in node.children().iter().rev() {
            stack.push((child, depth + 1));
        }
        let task_ext = node
            .extra
            .get("extensions")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter().find(|e| {
                    e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task")
                })
            });
        let Some(ext) = task_ext else {
            continue;
        };
        let content = ext.get("content");
        let start_ms = content
            .and_then(|c| c.get("start").or_else(|| c.get("startDate")))
            .and_then(Value::as_i64);
        let due_ms = content
            .and_then(|c| c.get("due").or_else(|| c.get("dueDate")))
            .and_then(Value::as_i64);
        let duration_ms = content
            .and_then(|c| c.get("duration"))
            .and_then(Value::as_i64);
        let progress = content
            .and_then(|c| c.get("progress"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let status = content
            .and_then(|c| c.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("todo")
            .to_string();
        let summary = content
            .and_then(|c| c.get("summary"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let assignees = content
            .and_then(|c| c.get("assignees"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| {
                        v.as_str()
                            .or_else(|| v.get("name").and_then(Value::as_str))
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let dependencies = content
            .and_then(|c| c.get("dependencies"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| {
                        let id = d.get("id").and_then(Value::as_str)?.to_string();
                        let ty = d
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("FS")
                            .to_string();
                        Some((id, ty))
                    })
                    .collect()
            })
            .unwrap_or_default();
        tasks.push(GanttTask {
            id: node.id.clone(),
            title: node.title_str().to_string(),
            depth,
            start_ms,
            due_ms,
            duration_ms,
            progress,
            status,
            summary,
            assignees,
            dependencies,
        });
    }
    tasks
}

// ---- 8. tools.mapShot ----

pub(super) fn map_shot(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let frame = text(args, "frame").unwrap_or("medium");
    if !matches!(frame, "none" | "small" | "medium" | "large") {
        return Err(CommandError::BadArgs(format!(
            "frame 应为 none/small/medium/large，收到 {frame}"
        )));
    }
    let aspect = text(args, "aspectRatio").unwrap_or("auto");
    if !matches!(aspect, "auto" | "1:1" | "4:3" | "16:9" | "3:4" | "9:16") {
        return Err(CommandError::BadArgs(format!(
            "aspectRatio 不受支持：{aspect}"
        )));
    }
    let shadow = flag(args, "shadow").unwrap_or(true);
    let overwrite = flag(args, "overwrite") == Some(true);

    let layout = layout_sheet(
        session.doc(),
        sheet_idx,
        &EstimateMeasurer,
        &Metrics::default(),
    )
    .ok_or_else(|| CommandError::Internal("画布无法排版".into()))?;

    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let (bytes, width, height, _) = mm_export::rasterize(
        &session.view().raster,
        None,
        RasterFormat::Png,
        session.doc(),
        &layout,
        &image,
    )
    .map_err(CommandError::BadArgs)?;

    let saved_path = if let Some(p) = text(args, "path") {
        if p.trim().is_empty() {
            return Err(CommandError::BadArgs("保存路径不能为空".into()));
        }
        let path = Path::new(p);
        write_export(path, &bytes, overwrite)?;
        Some(path.display().to_string())
    } else {
        None
    };

    let svg_preview = svg_with_images(session.doc(), &layout, &|entry| {
        session.package().entry_bytes(entry).ok().flatten()
    });

    Ok(json!({
        "sheetIndex": sheet_idx,
        "frame": frame,
        "aspectRatio": aspect,
        "shadow": shadow,
        "width": width,
        "height": height,
        "bytes": bytes.len(),
        "svgBytes": svg_preview.len(),
        "path": saved_path,
        "copied": flag(args, "copy").unwrap_or(saved_path.is_none()),
    }))
}

// ---- 9. tools.mergeFiles ----

pub(super) fn merge_files(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let paths_val = args
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("paths 必须为非空文件路径数组".into()))?;
    if paths_val.is_empty() {
        return Err(CommandError::BadArgs("paths 不能为空".into()));
    }
    let mode = text(args, "mode").unwrap_or("sheets");
    if mode != "sheets" && mode != "currentSheet" {
        return Err(CommandError::BadArgs(format!(
            "mode 应为 sheets 或 currentSheet，收到 {mode}"
        )));
    }
    let create_toc = flag(args, "createToc").unwrap_or(false);

    let mut source_docs = Vec::with_capacity(paths_val.len());
    for item in paths_val {
        let p = item
            .as_str()
            .ok_or_else(|| CommandError::BadArgs("paths 中每项必须是文件路径字符串".into()))?;
        let opened = Session::open(Path::new(p))?;
        source_docs.push((p.to_string(), opened));
    }

    let mut added_sheets = Vec::new();
    let mut added_topics = 0usize;

    if mode == "sheets" {
        for (_, src) in &source_docs {
            for src_sheet in src.doc().sheets() {
                let sheet_title = src_sheet.title.clone().unwrap_or_else(|| "合并画布".into());
                let new_sheet = session.new_sheet(sheet_title.clone())?;
                let new_root = new_sheet.root;
                let new_sheet_id = new_sheet.id.clone();
                let insert_idx = session.doc().sheets().len();
                session.apply(Op::InsertSheet {
                    index: insert_idx,
                    sheet: Box::new(new_sheet),
                })?;
                if let Some(src_root) = src.doc().topic(src_sheet.root) {
                    session.apply(Op::SetTitle {
                        topic: new_root,
                        title: src_root.title.clone(),
                    })?;
                    added_topics +=
                        1 + clone_subtree(session, src.doc(), src_sheet.root, new_root)?;
                }
                added_sheets.push(json!({ "id": new_sheet_id, "title": sheet_title }));
            }
        }
        if create_toc && !added_sheets.is_empty() {
            let toc_sheet = session.new_sheet("目录".into())?;
            let toc_root = toc_sheet.root;
            let toc_id = toc_sheet.id.clone();
            session.apply(Op::InsertSheet {
                index: 0,
                sheet: Box::new(toc_sheet),
            })?;
            session.apply(Op::SetTitle {
                topic: toc_root,
                title: Some("合并目录".into()),
            })?;
            for (idx, item) in added_sheets.iter().enumerate() {
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("画布")
                    .to_string();
                let (k, _) = session.new_topic(title)?;
                session.apply(Op::Attach {
                    topic: k,
                    parent: toc_root,
                    index: idx,
                })?;
            }
            added_sheets.insert(0, json!({ "id": toc_id, "title": "目录" }));
        }
    } else {
        let target_sheet = sheet(session, args)?;
        let target_root = session.doc().sheets()[target_sheet].root;
        let mut insert_pos = session
            .doc()
            .topic(target_root)
            .map_or(0, |t| t.children().len());
        for (_, src) in &source_docs {
            for src_sheet in src.doc().sheets() {
                let root_title = src
                    .doc()
                    .topic(src_sheet.root)
                    .map(|t| t.title_str().to_string())
                    .unwrap_or_else(|| "合并分支".into());
                let (branch_key, _) = session.new_topic(root_title)?;
                session.apply(Op::Attach {
                    topic: branch_key,
                    parent: target_root,
                    index: insert_pos,
                })?;
                insert_pos += 1;
                added_topics += 1 + clone_subtree(session, src.doc(), src_sheet.root, branch_key)?;
            }
        }
    }

    Ok(json!({
        "mode": mode,
        "mergedFiles": source_docs.len(),
        "addedSheets": added_sheets.len(),
        "addedTopics": added_topics,
        "totalSheets": session.doc().sheets().len(),
    }))
}

fn clone_subtree(
    session: &mut Session,
    src_doc: &mm_model::Document,
    src_parent: TopicKey,
    dst_parent: TopicKey,
) -> Result<usize, CommandError> {
    let Some(parent_node) = src_doc.topic(src_parent) else {
        return Ok(0);
    };
    let children: Vec<TopicKey> = parent_node.children().to_vec();
    let mut count = 0usize;
    for (idx, child_key) in children.into_iter().enumerate() {
        let Some(child_node) = src_doc.topic(child_key) else {
            continue;
        };
        let (new_key, _) = session.new_topic(child_node.title_str().to_string())?;
        session.apply(Op::Attach {
            topic: new_key,
            parent: dst_parent,
            index: idx,
        })?;
        count += 1;
        count += clone_subtree(session, src_doc, child_key, new_key)?;
    }
    Ok(count)
}

// ---- 10. tools.dataMasking ----

pub(super) fn data_masking(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let level = text(args, "level").unwrap_or("sensitive");
    if level != "sensitive" && level != "strict" {
        return Err(CommandError::BadArgs(format!(
            "level 应为 sensitive 或 strict，收到 {level}"
        )));
    }
    let in_place = flag(args, "inPlace").unwrap_or(false);
    let target_topic = topic(session, args, "topic")?;
    let sheet_idx = match target_topic {
        Some(k) => session
            .doc()
            .sheet_of(k)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?,
        None => sheet(session, args)?,
    };

    let (work_sheet, keys): (usize, Vec<TopicKey>) = if in_place || target_topic.is_some() {
        let list = match target_topic {
            Some(k) => session.doc().walk(k).collect(),
            None => {
                let root = session.doc().sheets()[sheet_idx].root;
                session.doc().walk(root).collect()
            }
        };
        (sheet_idx, list)
    } else {
        let src_sheet = session.doc().sheets()[sheet_idx].clone();
        let copy_title = format!(
            "{}（脱敏副本）",
            src_sheet.title.as_deref().unwrap_or("画布")
        );
        let new_sheet = session.new_sheet(copy_title)?;
        let new_root = new_sheet.root;
        let insert_idx = session.doc().sheets().len();
        session.apply(Op::InsertSheet {
            index: insert_idx,
            sheet: Box::new(new_sheet),
        })?;
        let src_root_title = session
            .doc()
            .topic(src_sheet.root)
            .map(|t| t.title_str().to_string())
            .unwrap_or_default();
        session.apply(Op::SetTitle {
            topic: new_root,
            title: Some(src_root_title),
        })?;
        let snapshot = session.doc().clone();
        let _ = clone_subtree(session, &snapshot, src_sheet.root, new_root)?;
        let list: Vec<TopicKey> = session.doc().walk(new_root).collect();
        (insert_idx, list)
    };

    let mut masked_count = 0usize;
    for key in keys {
        let Some(orig) = session.doc().topic(key).map(|t| t.title_str().to_string()) else {
            continue;
        };
        let masked = mask_text(&orig, level);
        if masked != orig {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(masked),
            })?;
            masked_count += 1;
        }
    }

    Ok(json!({
        "sheetIndex": work_sheet,
        "level": level,
        "inPlace": in_place,
        "maskedTopics": masked_count,
    }))
}

fn mask_text(input: &str, level: &str) -> String {
    if level == "strict" {
        let chars: Vec<char> = input.chars().collect();
        if chars.is_empty() {
            return String::new();
        }
        if chars.len() == 1 {
            return "*".into();
        }
        let mut out = String::new();
        out.push(chars[0]);
        for _ in 1..chars.len() {
            out.push('*');
        }
        return out;
    }

    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|tok| {
            if let Some(at) = tok.find('@')
                && at > 0
                && tok[at + 1..].contains('.')
            {
                let first = tok.chars().next().unwrap_or('*');
                return format!("{first}***{}", &tok[at..]);
            }
            let digit_count = tok.chars().filter(|c| c.is_ascii_digit()).count();
            if digit_count >= 4 {
                let mut seen = 0usize;
                return tok
                    .chars()
                    .map(|c| {
                        if c.is_ascii_digit() {
                            seen += 1;
                            if seen <= digit_count.saturating_sub(4) {
                                '*'
                            } else {
                                c
                            }
                        } else {
                            c
                        }
                    })
                    .collect();
            }
            tok.to_string()
        })
        .collect();
    tokens.join(" ")
}

fn collect_pitch_slides(session: &Session, sheet_idx: usize) -> Vec<Value> {
    let root = session.doc().sheets()[sheet_idx].root;
    let mut slides = Vec::new();
    let mut stack = vec![(root, 0usize)];
    while let Some((key, depth)) = stack.pop() {
        let Some(node) = session.doc().topic(key) else {
            continue;
        };
        let note = node
            .extra
            .get("notes")
            .and_then(|n| n.pointer("/plain/content"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        slides.push(json!({
            "index": slides.len(),
            "topic": node.id,
            "title": node.title_str(),
            "depth": depth,
            "note": note,
        }));
        for &child in node.children().iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    slides
}
