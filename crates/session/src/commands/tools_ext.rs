//! 实用工具与演说/甘特图导出扩展：修改图片、网页视频、大纲元素插入、
//! 演说者视图/预览/视频导出、甘特图图片导出、Map Shot、合并文件、隐私打码。

use super::{
    Args,
    fields::{Owner, set_extension, set_field},
    flag, id_of, index, required_topic, sheet, text, topic, write_export,
};
use crate::{CommandError, Session};
use mm_export::{
    GanttTask, PitchSlide, RasterFormat, render_gantt_svg, render_pitch_mp4, svg_to_raster,
    svg_with_images,
};
use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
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
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let (bytes, container, codec, width, height) = match ext.as_str() {
        "mp4" | "mov" => {
            let rich_slides = collect_pitch_slide_models(session, sheet_idx);
            let (mp4, w, h) = render_pitch_mp4(
                &rich_slides,
                session.view.pitch_options.theme,
                session.view.pitch_options.aspect_ratio,
                seconds_per_slide as u32,
                fps as u32,
            )
            .map_err(CommandError::BadArgs)?;
            (mp4, "mp4", Some("mjpeg"), Some(w), Some(h))
        }
        "json" => {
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
            let json_bytes = serde_json::to_vec_pretty(&payload)
                .map_err(|e| CommandError::Internal(e.to_string()))?;
            (json_bytes, "storyboard-json", None, None, None)
        }
        other => {
            return Err(CommandError::BadArgs(format!(
                "演说视频导出仅支持 .mp4/.mov 视频或 .json 分镜脚本，收到 .{other}"
            )));
        }
    };
    write_export(path, &bytes, overwrite)?;

    Ok(json!({
        "path": path.display().to_string(),
        "sheetIndex": sheet_idx,
        "container": container,
        "codec": codec,
        "width": width,
        "height": height,
        "slides": slides.len(),
        "fps": fps,
        "totalSeconds": total_seconds,
        "bytes": bytes.len(),
    }))
}

fn collect_pitch_slide_models(session: &Session, sheet_idx: usize) -> Vec<PitchSlide> {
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
            .unwrap_or_default()
            .to_string();
        let bullets: Vec<String> = node
            .children()
            .iter()
            .filter_map(|&ck| session.doc().topic(ck))
            .map(|c| c.title_str().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        slides.push(PitchSlide {
            index: slides.len(),
            title: node.title_str().to_string(),
            depth,
            note,
            bullets,
        });
        for &child in node.children().iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    slides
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

    let mut added_sheets: Vec<(String, String, String)> = Vec::new();
    let mut added_topics = 0usize;
    let mut migrated_resources = 0usize;
    let mut migrated_relationships = 0usize;

    if mode == "sheets" {
        for (_, src) in &source_docs {
            for src_sheet in src.doc().sheets() {
                let sheet_title = src_sheet.title.clone().unwrap_or_else(|| "合并画布".into());
                let new_sheet = session.new_sheet(sheet_title.clone())?;
                let new_root = new_sheet.root;
                let new_sheet_id = new_sheet.id.clone();
                let new_root_id = session
                    .doc()
                    .topic(new_root)
                    .map(|t| t.id.clone())
                    .unwrap_or_default();
                let insert_idx = session.doc().sheets().len();
                session.apply(Op::InsertSheet {
                    index: insert_idx,
                    sheet: Box::new(new_sheet),
                })?;

                let mut id_map = HashMap::new();
                if src.doc().topic(src_sheet.root).is_some() {
                    let (topics, resources) = clone_subtree_rich(
                        session,
                        Some(src),
                        src.doc(),
                        src_sheet.root,
                        new_root,
                        &mut id_map,
                    )?;
                    added_topics += topics;
                    migrated_resources += resources;
                }

                // 保留源画布的样式/主题等附加字段，并重映射关系线端点 ID
                for (field_name, field_val) in &src_sheet.extra {
                    if field_name == "relationships" {
                        continue;
                    }
                    set_field(
                        session,
                        Owner::Sheet(insert_idx),
                        field_name,
                        Some(field_val.clone()),
                    )?;
                }
                if let Some(rels) = src_sheet
                    .extra
                    .get("relationships")
                    .and_then(Value::as_array)
                {
                    let mut remapped = Vec::new();
                    for rel in rels {
                        let Some(obj) = rel.as_object() else {
                            continue;
                        };
                        let Some(e1) = obj.get("end1Id").and_then(Value::as_str) else {
                            continue;
                        };
                        let Some(e2) = obj.get("end2Id").and_then(Value::as_str) else {
                            continue;
                        };
                        let (Some(new_e1), Some(new_e2)) = (id_map.get(e1), id_map.get(e2)) else {
                            continue;
                        };
                        let mut cloned_rel = obj.clone();
                        cloned_rel.insert("id".into(), json!(session.fresh_id()));
                        cloned_rel.insert("end1Id".into(), json!(new_e1));
                        cloned_rel.insert("end2Id".into(), json!(new_e2));
                        remapped.push(Value::Object(cloned_rel));
                    }
                    if !remapped.is_empty() {
                        migrated_relationships += remapped.len();
                        let endpoints: Vec<TopicKey> = remapped
                            .iter()
                            .flat_map(|rel| {
                                [
                                    rel.get("end1Id").and_then(Value::as_str),
                                    rel.get("end2Id").and_then(Value::as_str),
                                ]
                            })
                            .flatten()
                            .filter_map(|tid| session.doc().find(tid))
                            .collect();
                        session.apply(Op::SetRelationshipList {
                            sheet: insert_idx,
                            value: Some(Value::Array(remapped)),
                        })?;
                        for ep in endpoints {
                            if !session.doc().topic(ep).is_some_and(|t| t.pinned) {
                                session.apply(Op::SetPinned {
                                    topic: ep,
                                    pinned: true,
                                })?;
                            }
                        }
                    }
                }

                added_sheets.push((new_sheet_id, sheet_title, new_root_id));
            }
        }
        if create_toc && !added_sheets.is_empty() {
            let toc_sheet = session.new_sheet("目录".into())?;
            let toc_root = toc_sheet.root;
            let toc_id = toc_sheet.id.clone();
            let toc_root_id = session
                .doc()
                .topic(toc_root)
                .map(|t| t.id.clone())
                .unwrap_or_default();
            session.apply(Op::InsertSheet {
                index: 0,
                sheet: Box::new(toc_sheet),
            })?;
            session.apply(Op::SetTitle {
                topic: toc_root,
                title: Some("合并目录".into()),
            })?;
            for (idx, (_, title, target_root_id)) in added_sheets.iter().enumerate() {
                let (k, _) = session.new_topic(title.clone())?;
                session.apply(Op::Attach {
                    topic: k,
                    parent: toc_root,
                    index: idx,
                })?;
                if !target_root_id.is_empty() {
                    set_field(
                        session,
                        Owner::Topic(k),
                        "href",
                        Some(json!(format!("xmind:#{target_root_id}"))),
                    )?;
                }
            }
            added_sheets.insert(0, (toc_id, "目录".into(), toc_root_id));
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
                let mut id_map = HashMap::new();
                let (topics, resources) = clone_subtree_rich(
                    session,
                    Some(src),
                    src.doc(),
                    src_sheet.root,
                    branch_key,
                    &mut id_map,
                )?;
                added_topics += topics;
                migrated_resources += resources;
            }
        }
    }

    Ok(json!({
        "mode": mode,
        "mergedFiles": source_docs.len(),
        "addedSheets": added_sheets.len(),
        "addedTopics": added_topics,
        "migratedResources": migrated_resources,
        "migratedRelationships": migrated_relationships,
        "totalSheets": session.doc().sheets().len(),
    }))
}

/// 迭代式（显式栈）完整克隆子树：保留标题、结构、折叠、样式、笔记、标签、标记、扩展、
/// 迁移源包内 `xap:resources/...` 字节到目标包，并重映射子树内部 `xmind:#` 主题引用与任务依赖。
fn clone_subtree_rich(
    session: &mut Session,
    src_session: Option<&Session>,
    src_doc: &mm_model::Document,
    src_root: TopicKey,
    dst_root: TopicKey,
    id_map: &mut HashMap<String, String>,
) -> Result<(usize, usize), CommandError> {
    let mut cloned_keys: Vec<TopicKey> = Vec::new();
    let mut stack: Vec<(TopicKey, TopicKey)> = vec![(src_root, dst_root)];
    let mut topics_count = 0usize;
    let mut resource_map: HashMap<String, String> = HashMap::new();

    while let Some((src_key, dst_key)) = stack.pop() {
        let Some(src_node) = src_doc.topic(src_key) else {
            continue;
        };
        let dst_id = session
            .doc()
            .topic(dst_key)
            .map(|t| t.id.clone())
            .unwrap_or_default();
        id_map.insert(src_node.id.clone(), dst_id);
        topics_count += 1;
        cloned_keys.push(dst_key);

        session.apply(Op::SetTitle {
            topic: dst_key,
            title: src_node.title.clone(),
        })?;
        if src_node.folded {
            session.apply(Op::SetFolded {
                topic: dst_key,
                folded: true,
            })?;
        }
        if src_node.structure.is_some() {
            session.apply(Op::SetStructure {
                topic: dst_key,
                structure: src_node.structure.clone(),
            })?;
        }

        // 复制所有附加字段，并把源包资源真实打包迁移进目标包（按源条目去重）
        for (k, v) in &src_node.extra {
            let mut cloned_val = v.clone();
            if k == "style"
                && let Some(style_obj) = cloned_val.as_object_mut()
                && style_obj.get("id").is_some_and(Value::is_string)
            {
                style_obj.insert("id".into(), json!(session.fresh_id()));
            }
            if let Some(src_s) = src_session {
                migrate_xap_resources(session, src_s, &mut cloned_val, &mut resource_map);
            }
            set_field(session, Owner::Topic(dst_key), k, Some(cloned_val))?;
        }

        let children: Vec<TopicKey> = src_node.children().to_vec();
        let mut child_pairs = Vec::with_capacity(children.len());
        for (idx, child_key) in children.into_iter().enumerate() {
            let Some(child_node) = src_doc.topic(child_key) else {
                continue;
            };
            let (new_child, _) = session.new_topic(child_node.title_str().to_string())?;
            session.apply(Op::Attach {
                topic: new_child,
                parent: dst_key,
                index: idx,
            })?;
            child_pairs.push((child_key, new_child));
        }
        for pair in child_pairs.into_iter().rev() {
            stack.push(pair);
        }
    }

    // 重映射子树内部主题链接和任务依赖 ID
    for dst_key in cloned_keys {
        let href = session
            .doc()
            .topic(dst_key)
            .and_then(|t| t.extra.get("href"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(h) = href
            && let Some(old_id) = h.strip_prefix("xmind:#")
            && let Some(new_id) = id_map.get(old_id)
        {
            set_field(
                session,
                Owner::Topic(dst_key),
                "href",
                Some(json!(format!("xmind:#{new_id}"))),
            )?;
        }
        let exts = session
            .doc()
            .topic(dst_key)
            .and_then(|t| t.extra.get("extensions"))
            .and_then(Value::as_array)
            .cloned();
        if let Some(mut arr) = exts {
            let mut changed = false;
            for ext in &mut arr {
                if ext.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task")
                    && let Some(deps) = ext
                        .pointer_mut("/content/dependencies")
                        .and_then(Value::as_array_mut)
                {
                    for dep in deps {
                        let new_dep_id = dep
                            .get("id")
                            .and_then(Value::as_str)
                            .and_then(|old| id_map.get(old))
                            .cloned();
                        if let Some(new) = new_dep_id
                            && let Some(obj) = dep.as_object_mut()
                        {
                            obj.insert("id".into(), json!(new));
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                set_field(
                    session,
                    Owner::Topic(dst_key),
                    "extensions",
                    Some(Value::Array(arr)),
                )?;
            }
        }
    }

    Ok((topics_count, resource_map.len()))
}

fn migrate_xap_resources(
    session: &mut Session,
    src_session: &Session,
    value: &mut Value,
    resource_map: &mut HashMap<String, String>,
) {
    fn walk_value(
        session: &mut Session,
        src_session: &Session,
        v: &mut Value,
        resource_map: &mut HashMap<String, String>,
    ) {
        match v {
            Value::String(s) => {
                if let Some(entry_name) = s.strip_prefix("xap:resources/")
                    && !entry_name.is_empty()
                    && !entry_name.contains(['/', '\\'])
                {
                    if let Some(existing) = resource_map.get(entry_name) {
                        *s = existing.clone();
                        return;
                    }
                    let full_entry = format!("resources/{entry_name}");
                    if let Ok(Some(bytes)) = src_session.package().entry_bytes(&full_entry) {
                        let (_, new_uri) = session.stage_resource(bytes, Some(entry_name));
                        resource_map.insert(entry_name.to_string(), new_uri.clone());
                        *s = new_uri;
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk_value(session, src_session, item, resource_map);
                }
            }
            Value::Object(map) => {
                for (_, val) in map.iter_mut() {
                    walk_value(session, src_session, val, resource_map);
                }
            }
            _ => {}
        }
    }
    walk_value(session, src_session, value, resource_map);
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
    let output_path = text(args, "path").map(str::trim).filter(|s| !s.is_empty());
    let overwrite = flag(args, "overwrite") == Some(true);
    let target_topic = topic(session, args, "topic")?;
    let sheet_idx = match target_topic {
        Some(k) => session
            .doc()
            .sheet_of(k)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?,
        None => sheet(session, args)?,
    };

    // 模式 A：输出为完全独立的脱敏 .xmind 文件（不含原明文画布、不含原敏感附件字节）
    if let Some(out_path_str) = output_path {
        let mut isolated = Session::blank();
        let src_sheet = session.doc().sheets()[sheet_idx].clone();
        let isolated_root = isolated.doc().sheets()[0].root;
        let masked_sheet_title = mask_text(src_sheet.title.as_deref().unwrap_or("画布"), level);
        let mut id_map = HashMap::new();
        let src_doc = session.doc().clone();
        isolated.run_in_txn(|iso| {
            iso.apply(Op::SetSheetTitle {
                sheet: 0,
                title: Some(format!("{masked_sheet_title}（脱敏）")),
            })?;
            let _ = clone_subtree_rich(
                iso,
                None,
                &src_doc,
                src_sheet.root,
                isolated_root,
                &mut id_map,
            )?;
            // 保留无敏感性的画布样式并脱敏关系线标题
            for (k, v) in &src_sheet.extra {
                if k == "relationships" {
                    if let Some(rels) = v.as_array() {
                        let mut remapped = Vec::new();
                        for rel in rels {
                            let Some(obj) = rel.as_object() else {
                                continue;
                            };
                            let (Some(e1), Some(e2)) = (
                                obj.get("end1Id")
                                    .and_then(Value::as_str)
                                    .and_then(|id| id_map.get(id)),
                                obj.get("end2Id")
                                    .and_then(Value::as_str)
                                    .and_then(|id| id_map.get(id)),
                            ) else {
                                continue;
                            };
                            let mut cloned_rel = obj.clone();
                            cloned_rel.insert("id".into(), json!(iso.fresh_id()));
                            cloned_rel.insert("end1Id".into(), json!(e1));
                            cloned_rel.insert("end2Id".into(), json!(e2));
                            if let Some(t) = cloned_rel.get("title").and_then(Value::as_str) {
                                cloned_rel.insert("title".into(), json!(mask_text(t, level)));
                            }
                            remapped.push(Value::Object(cloned_rel));
                        }
                        if !remapped.is_empty() {
                            let endpoints: Vec<TopicKey> = remapped
                                .iter()
                                .flat_map(|rel| {
                                    [
                                        rel.get("end1Id").and_then(Value::as_str),
                                        rel.get("end2Id").and_then(Value::as_str),
                                    ]
                                })
                                .flatten()
                                .filter_map(|tid| iso.doc().find(tid))
                                .collect();
                            iso.apply(Op::SetRelationshipList {
                                sheet: 0,
                                value: Some(Value::Array(remapped)),
                            })?;
                            for ep in endpoints {
                                if !iso.doc().topic(ep).is_some_and(|t| t.pinned) {
                                    iso.apply(Op::SetPinned {
                                        topic: ep,
                                        pinned: true,
                                    })?;
                                }
                            }
                        }
                    }
                } else if k != "extensions" {
                    set_field(iso, Owner::Sheet(0), k, Some(v.clone()))?;
                }
            }
            Ok(())
        })?;

        let keys: Vec<TopicKey> = isolated.doc().walk(isolated_root).collect();
        let mut masked_count = 0usize;
        let mut stripped_attachments = 0usize;
        isolated.run_in_txn(|iso| {
            for key in keys {
                let (changed, stripped) = mask_topic_all_fields(iso, key, level)?;
                if changed {
                    masked_count += 1;
                }
                stripped_attachments += stripped;
            }
            Ok(())
        })?;

        isolated.save_to(Path::new(out_path_str), overwrite)?;
        return Ok(json!({
            "sheetIndex": 0,
            "level": level,
            "inPlace": false,
            "independentFile": true,
            "path": out_path_str,
            "sheets": isolated.doc().sheets().len(),
            "maskedTopics": masked_count,
            "strippedAttachments": stripped_attachments,
        }));
    }

    // 模式 B：在当前文档中原地脱敏或生成脱敏副本画布（可撤销）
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
            mask_text(src_sheet.title.as_deref().unwrap_or("画布"), level)
        );
        let new_sheet = session.new_sheet(copy_title)?;
        let new_root = new_sheet.root;
        let insert_idx = session.doc().sheets().len();
        session.apply(Op::InsertSheet {
            index: insert_idx,
            sheet: Box::new(new_sheet),
        })?;
        let snapshot = session.doc().clone();
        let mut id_map = HashMap::new();
        let _ = clone_subtree_rich(
            session,
            None,
            &snapshot,
            src_sheet.root,
            new_root,
            &mut id_map,
        )?;
        let list: Vec<TopicKey> = session.doc().walk(new_root).collect();
        (insert_idx, list)
    };

    let mut masked_count = 0usize;
    let mut stripped_attachments = 0usize;
    for key in keys {
        let (changed, stripped) = mask_topic_all_fields(session, key, level)?;
        if changed {
            masked_count += 1;
        }
        stripped_attachments += stripped;
    }
    // 同时脱敏工作画布的关系线标题
    if let Some(rels) = session.doc().sheets()[work_sheet]
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .cloned()
    {
        let mut updated = rels.clone();
        let mut rel_changed = false;
        for rel in &mut updated {
            if let Some(obj) = rel.as_object_mut()
                && let Some(t) = obj.get("title").and_then(Value::as_str)
            {
                let m = mask_text(t, level);
                if m != t {
                    obj.insert("title".into(), json!(m));
                    rel_changed = true;
                }
            }
        }
        if rel_changed {
            session.apply(Op::SetRelationshipList {
                sheet: work_sheet,
                value: Some(Value::Array(updated)),
            })?;
        }
    }

    Ok(json!({
        "sheetIndex": work_sheet,
        "level": level,
        "inPlace": in_place,
        "independentFile": false,
        "containsOriginalSheet": !in_place && target_topic.is_none(),
        "maskedTopics": masked_count,
        "strippedAttachments": stripped_attachments,
    }))
}

/// 深度脱敏单个主题的标题、笔记（含清除富文本副字段）、标签、链接、附件、负责人与评论。
fn mask_topic_all_fields(
    session: &mut Session,
    key: TopicKey,
    level: &str,
) -> Result<(bool, usize), CommandError> {
    let mut changed = false;
    let mut stripped_attachments = 0usize;

    // 1. 标题
    if let Some(orig) = session.doc().topic(key).map(|t| t.title_str().to_string()) {
        let masked = mask_text(&orig, level);
        if masked != orig {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(masked),
            })?;
            changed = true;
        }
    }

    // 2. 笔记（脱敏纯文本并移除可能含原文的 realHTML / ops 副字段）
    let notes_opt = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("notes"))
        .cloned();
    if let Some(mut notes) = notes_opt
        && let Some(obj) = notes.as_object_mut()
    {
        let mut note_changed = false;
        if let Some(plain_text) = obj
            .get("plain")
            .and_then(|p| p.get("content"))
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            let masked = mask_text(&plain_text, level);
            if masked != plain_text {
                obj.insert("plain".into(), json!({ "content": masked }));
                obj.remove("realHTML");
                obj.remove("ops");
                note_changed = true;
            }
        }
        if note_changed {
            set_field(session, Owner::Topic(key), "notes", Some(notes))?;
            changed = true;
        }
    }

    // 3. 标签
    let labels_opt = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("labels"))
        .and_then(Value::as_array)
        .cloned();
    if let Some(labels) = labels_opt {
        let mut label_changed = false;
        let masked_labels: Vec<Value> = labels
            .into_iter()
            .map(|v| {
                if let Some(s) = v.as_str() {
                    let m = mask_text(s, level);
                    if m != s {
                        label_changed = true;
                    }
                    json!(m)
                } else {
                    v
                }
            })
            .collect();
        if label_changed {
            set_field(
                session,
                Owner::Topic(key),
                "labels",
                Some(Value::Array(masked_labels)),
            )?;
            changed = true;
        }
    }

    // 4. 链接与包内附件（剥离敏感附件引用与本地路径元数据）
    let href_opt = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("href"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(href) = href_opt {
        if href.starts_with("xap:resources/") {
            set_field(session, Owner::Topic(key), "href", None)?;
            stripped_attachments += 1;
            changed = true;
        } else if !href.starts_with("xmind:#") {
            let masked = mask_text(&href, level);
            if masked != href {
                set_field(session, Owner::Topic(key), "href", Some(json!(masked)))?;
                changed = true;
            }
        }
    }
    if session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("fileAttachmentMeta"))
        .is_some()
    {
        set_field(session, Owner::Topic(key), "fileAttachmentMeta", None)?;
        changed = true;
    }

    // 5. 扩展：剥离附件扩展路径、脱敏任务负责人和隐藏评论
    let exts_opt = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("extensions"))
        .and_then(Value::as_array)
        .cloned();
    if let Some(exts) = exts_opt {
        let mut ext_changed = false;
        let mut next_exts = Vec::with_capacity(exts.len());
        for mut ext in exts {
            let provider = ext
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if provider == "org.xmind.ui.attachment" || provider == "org.xmind.ui.attachment-meta" {
                ext_changed = true;
                continue;
            }
            if provider == "org.xmind.ui.task"
                && let Some(assignees) = ext
                    .pointer_mut("/content/assignees")
                    .and_then(Value::as_array_mut)
            {
                for item in assignees {
                    if let Some(s) = item.as_str() {
                        let m = mask_text(s, "strict");
                        if m != s {
                            *item = json!(m);
                            ext_changed = true;
                        }
                    } else if let Some(obj) = item.as_object_mut()
                        && let Some(name) = obj.get("name").and_then(Value::as_str)
                    {
                        let m = mask_text(name, "strict");
                        if m != name {
                            obj.insert("name".into(), json!(m));
                            ext_changed = true;
                        }
                    }
                }
            }
            if provider.contains("comment")
                && let Some(content) = ext.get_mut("content")
            {
                mask_json_strings(content, level, &mut ext_changed);
            }
            next_exts.push(ext);
        }
        if ext_changed {
            let val = if next_exts.is_empty() {
                None
            } else {
                Some(Value::Array(next_exts))
            };
            set_field(session, Owner::Topic(key), "extensions", val)?;
            changed = true;
        }
    }

    Ok((changed, stripped_attachments))
}

fn mask_json_strings(v: &mut Value, level: &str, changed: &mut bool) {
    match v {
        Value::String(s) => {
            let m = mask_text(s, level);
            if m != *s {
                *s = m;
                *changed = true;
            }
        }
        Value::Array(arr) => {
            for item in arr {
                mask_json_strings(item, level, changed);
            }
        }
        Value::Object(map) => {
            for (_, val) in map.iter_mut() {
                mask_json_strings(val, level, changed);
            }
        }
        _ => {}
    }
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

    let tokens: Vec<String> = input.split_whitespace().map(mask_sensitive_token).collect();
    tokens.join(" ")
}

fn mask_sensitive_token(tok: &str) -> String {
    // 识别可能紧跟中文/标点前缀的邮箱（如 "内部备注：hr@corp.com"）
    if let Some(at) = tok.find('@')
        && at > 0
        && tok[at + 1..].contains('.')
    {
        let before = &tok[..at];
        let local_start = before
            .rfind(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
            })
            .map_or(0, |idx| {
                idx + before[idx..].chars().next().map_or(1, char::len_utf8)
            });
        let prefix = &tok[..local_start];
        let local = &tok[local_start..at];
        if !local.is_empty() {
            let first = local.chars().next().unwrap_or('*');
            return format!("{prefix}{first}***{}", &tok[at..]);
        }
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
