use super::*;
use mm_export::RasterFormat;
pub(super) fn export_png(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, RasterFormat::Png)
}
pub(super) fn export_jpeg(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, RasterFormat::Jpeg)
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
    let layout = layout_sheet(session.doc(), index, &EstimateMeasurer, &Metrics::default())
        .ok_or_else(|| CommandError::BadArgs("无法计算布局".into()))?;

    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };

    let stamp = export_date(session.view().raster.date)?;
    let (bytes, width, height, skipped) = mm_export::rasterize(
        &session.view().raster,
        stamp.as_deref(),
        format,
        session.doc(),
        &layout,
        &image,
    )
    .map_err(CommandError::BadArgs)?;

    if overwrite {
        store::write_atomic(path, &bytes)?;
    } else {
        // 「不覆盖」由写入本身原子地保证：先 exists 再写有竞态，另一个进程可能在
        // 检查通过之后、写入之前创建同名文件。write_new 用临时文件加硬链接落盘，
        // 目标已存在（含并发创建）时返回 AlreadyExists，绝不替换。
        match store::write_new(path, &bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(CommandError::BadArgs(
                    "文件已存在，需要 overwrite=true".into(),
                ));
            }
            Err(e) => return Err(e.into()),
        }
    }

    let (skipped_rel, skipped_rel_titles) = skipped_relationships(session, index);
    Ok(json!({
        "path": path_str,"date":stamp,
        "topics": layout.nodes.len(),
        "width": width,
        "skippedImages": skipped,
        "height": height,
        "unsupportedStructure": layout.unsupported_structure,
        "skippedTopics": layout.skipped_aux,
        // 图片导出还没有实现联系线渲染：条数与带标题的条数如实报告。
        "skippedRelationships": skipped_rel,
        "skippedRelationshipTitles": skipped_rel_titles,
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
