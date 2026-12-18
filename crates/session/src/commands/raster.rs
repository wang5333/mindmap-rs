use super::*;
/// 执行 `export.png` 命令：将当前画布导出为 PNG 文件。
pub(super) fn export_png(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);

    // 后缀必须为 .png
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        return Err(CommandError::BadArgs("后缀必须为 .png".into()));
    }

    // 若文件已存在且未指定 overwrite，则拒绝
    if path.try_exists()? && flag(args, "overwrite") != Some(true) {
        return Err(CommandError::BadArgs(
            "文件已存在，需要 overwrite=true".into(),
        ));
    }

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

    let (bytes, width, height, skipped) =
        mm_export::png(session.doc(), &layout, &image).map_err(CommandError::BadArgs)?;

    store::write_atomic(path, &bytes)?;

    Ok(json!({
        "path": path_str,
        "topics": layout.nodes.len(),
        "width": width,
        "skippedImages": skipped,
        "height": height,
        "unsupportedStructure": layout.unsupported_structure,
        "skippedTopics": layout.skipped_aux,
    }))
}
