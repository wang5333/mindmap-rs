use super::*;
use mm_export::RasterFormat;
use std::path::PathBuf;
pub(super) fn export_png(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, RasterFormat::Png)
}
pub(super) fn export_jpeg(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, RasterFormat::Jpeg)
}

/// 一张画布的渲染结果（含附加物与叠加层）。
/// 单画布渲染结果。
struct RenderedSheet {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    skipped_images: usize,
    adornments: mm_export::Adornments,
    layout: mm_layout::SheetLayout,
}

fn render_one(
    session: &Session,
    sheet_idx: usize,
    branch: Option<TopicKey>,
    format: RasterFormat,
) -> Result<RenderedSheet, CommandError> {
    let (layout, adornments) = match branch {
        Some(key) => export_helpers::branch_layout_adornments(session, sheet_idx, key)?,
        None => export_helpers::layout_with_adornments(session, sheet_idx)?,
    };
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let stamp = export_date(session.view().raster.date)?;
    let overlays = export_helpers::export_overlays(session, sheet_idx, true);
    let (bytes, width, height, skipped) = mm_export::rasterize_full(
        &session.view().raster,
        stamp.as_deref(),
        format,
        &mm_export::SceneInput {
            doc: session.doc(),
            layout: &layout,
            image: &image,
            adornments: Some(&adornments),
            overlays: &overlays,
        },
    )
    .map_err(CommandError::BadArgs)?;
    Ok(RenderedSheet {
        bytes,
        width,
        height,
        skipped_images: skipped,
        adornments,
        layout,
    })
}

/// 多画布导出时的文件名：`<stem>-<序号>.<ext>`。只有一个文件时仍用原名。
fn sheet_path(path: &Path, idx: usize, count: usize) -> PathBuf {
    if count <= 1 {
        return path.to_path_buf();
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sheet");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
    path.with_file_name(format!("{stem}-{}.{ext}", idx + 1))
}

fn export(session: &mut Session, args: &Args, format: RasterFormat) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);

    if !format.accepts(path) {
        return Err(CommandError::BadArgs("图片扩展名与导出格式不符".into()));
    }
    let overwrite = flag(args, "overwrite") == Some(true);

    if let Some(source) = session.path()
        && path.try_exists()?
        && source.canonicalize()? == path.canonicalize()?
    {
        return Err(CommandError::BadArgs("不能用图片覆盖当前文件".into()));
    }
    let index = sheet(session, args)?;
    let content = export_helpers::image_content_mode(session);
    let branch = match content.as_str() {
        "branch" => {
            // branch 范围：优先显式 topic 参数，其次会话当前分支，最后整张画布。
            match topic(session, args, "topic")? {
                Some(key) => Some(key),
                None => session.branch_root(index),
            }
        }
        _ => {
            if topic(session, args, "topic")?.is_some() {
                return Err(CommandError::BadArgs(
                    "topic 参数只在 export.image.content 为 branch 时生效".into(),
                ));
            }
            None
        }
    };

    let targets: Vec<usize> = if content == "allSheets" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![index]
    };

    let write_bytes = |target: &Path, bytes: &[u8]| -> Result<(), CommandError> {
        if overwrite {
            store::write_atomic(target, bytes)?;
        } else {
            // 「不覆盖」由写入本身原子地保证：先 exists 再写有竞态，另一个进程可能在
            // 检查通过之后、写入之前创建同名文件。write_new 用临时文件加硬链接落盘，
            // 目标已存在（含并发创建）时返回 AlreadyExists，绝不替换。
            match store::write_new(target, bytes) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(CommandError::BadArgs(
                        "文件已存在，需要 overwrite=true".into(),
                    ));
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    };

    let stamp = export_date(session.view().raster.date)?;
    let mut files = Vec::new();
    let mut first: Option<(
        u32,
        u32,
        usize,
        mm_export::Adornments,
        mm_layout::SheetLayout,
    )> = None;
    for (n, &sheet_idx) in targets.iter().enumerate() {
        let rendered = render_one(session, sheet_idx, branch, format)?;
        let (width, height, skipped) = (rendered.width, rendered.height, rendered.skipped_images);
        let bytes = rendered.bytes.clone();
        let adornments = rendered.adornments.clone();
        let layout = rendered.layout.clone();
        let target = sheet_path(path, n, targets.len());
        if target == path
            && let Some(source) = session.path()
            && target.try_exists()?
            && source.canonicalize()? == target.canonicalize()?
        {
            return Err(CommandError::BadArgs("不能用图片覆盖当前文件".into()));
        }
        write_bytes(&target, &bytes)?;
        if n == 0 {
            first = Some((width, height, skipped, adornments.clone(), layout.clone()));
        }
        files.push(json!({
            "path": target.display().to_string(),
            "sheetIndex": sheet_idx,
            "width": width,
            "height": height,
            "topics": layout.nodes.len(),
            "renderedRelationships": adornments.rendered_relationships,
        }));
    }
    let (width, height, skipped, adornments, layout) =
        first.ok_or_else(|| CommandError::BadArgs("没有可导出的画布".into()))?;
    // 一致性自检：文件里的关系线总数必须等于画出+跳过的条数。
    let (total_rel, _) = skipped_relationships(session, index);
    debug_assert_eq!(
        total_rel,
        adornments.rendered_relationships + adornments.skipped_relationships,
        "关系线统计必须守恒"
    );
    Ok(json!({
        "path": if targets.len() > 1 { Value::Null } else { json!(path_str) },
        "files": files,
        "content": content,
        "branch": branch.map(|k| id_of(session, k)),
        "date": stamp,
        "topics": layout.nodes.len(),
        "width": width,
        "skippedImages": skipped,
        "height": height,
        "unsupportedStructure": layout.unsupported_structure,
        "skippedTopics": layout.skipped_aux,
        "renderedRelationships": adornments.rendered_relationships,
        "renderedRelationshipTitles": adornments.rendered_relationship_titles,
        "skippedRelationships": adornments.skipped_relationships,
        "skippedRelationshipTitles": adornments.skipped_relationship_titles,
        "skippedSummaries": adornments.skipped_summaries,
        "skippedCallouts": adornments.skipped_callouts,
        "skippedBoundaries": adornments.skipped_boundaries,
        "watermarkNote": export_helpers::watermark_image_unsupported(session, index),
    }))
}

pub(super) fn scale(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let n = args
        .get("scale")
        .and_then(Value::as_u64)
        .ok_or_else(|| CommandError::BadArgs("缺少 scale 参数".into()))?;
    if !(1..=3).contains(&n) {
        return Err(CommandError::BadArgs(format!(
            "scale 仅支持 1、2、3，收到 {n}"
        )));
    }
    s.view.raster.scale = n as u32;
    Ok(json!({"scale": n}))
}

pub(super) fn aspect(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    const ALLOWED: &[&str] = &["auto", "1:1", "4:3", "16:9", "3:4", "9:16"];
    let key =
        text(args, "aspectRatio").ok_or_else(|| CommandError::BadArgs("aspectRatio".into()))?;
    let found = ALLOWED.iter().find(|&&a| a == key);
    match found {
        Some(&a) => {
            s.view.raster.aspect = a;
            Ok(json!({"aspectRatio": a}))
        }
        None => Err(CommandError::BadArgs(format!(
            "aspectRatio: {key}, 允许: {ALLOWED:?}"
        ))),
    }
}

pub(super) fn frame(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let margin = match text(args, "frame") {
        Some("none") => 0u32,
        Some("small") => 16u32,
        Some("medium") => 32u32,
        Some("large") => 64u32,
        other => return Err(CommandError::BadArgs(format!("无效边距 {other:?}"))),
    };
    s.view.raster.margin = margin;
    Ok(json!({ "frame":text(args,"frame"),"margin": margin }))
}

pub(super) fn background(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let bg = match text(args, "background") {
        Some("auto") => None,
        Some(hex) if hex.len() == 7 => {
            let c = mm_style::Color::parse(hex)
                .ok_or_else(|| CommandError::BadArgs(format!("非法颜色 {hex}")))?;
            Some([c.r, c.g, c.b])
        }
        _ => return Err(CommandError::BadArgs("背景色请用 #RRGGBB 或 auto".into())),
    };
    s.view.raster.background = bg;
    Ok(json!({"background": text(args,"background")}))
}

pub(super) fn transparent(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let val = flag(args, "transparent")
        .ok_or_else(|| CommandError::BadArgs("透明选项需要布尔值".into()))?;
    s.view.raster.transparent = val;
    Ok(json!({"transparent": val}))
}

pub(super) fn radius(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let r = args
        .get("radius")
        .and_then(Value::as_u64)
        .ok_or_else(|| CommandError::BadArgs("缺少 radius 参数".into()))?;
    if r > 128 {
        return Err(CommandError::BadArgs(format!(
            "radius 超出范围 0..=128，收到 {}",
            r
        )));
    }
    s.view.raster.radius = r as u32;
    Ok(json!({ "radius": r }))
}

pub(super) fn shadow(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = match flag(args, "shadow") {
        Some(v) => v,
        None => return Err(CommandError::BadArgs(String::from("缺少参数 shadow"))),
    };
    s.view.raster.shadow = enabled;
    Ok(json!({"shadow": enabled}))
}

pub(super) fn date(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled: Option<bool> = flag(args, "date");
    let enabled = match enabled {
        Some(v) => v,
        None => return Err(CommandError::BadArgs(String::from("缺少 date 参数"))),
    };
    s.view.raster.date = enabled;
    Ok(json!({"date": enabled}))
}
fn export_date(enabled: bool) -> Result<Option<String>, CommandError> {
    if !enabled {
        return Ok(None);
    }
    let now = time::OffsetDateTime::now_local()
        .map_err(|e| CommandError::BadArgs(format!("获取本地时间失败: {}", e)))?;
    Ok(Some(now.date().to_string()))
}
