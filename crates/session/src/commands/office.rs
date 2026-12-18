//! Office 文档导出：Word（export.word）、Excel（export.excel）与 PowerPoint。
//!
//! 写法为本软件自定、未经原版确认。只导出普通子主题的标题和纯文本备注。

use super::*;

const OFFICE_NOTE: &str = "写法为本软件自定、未经原版确认：只导出普通子主题的标题和纯文本备注";

fn destination<'a>(args: &'a Args, ext: &str) -> Result<(&'a str, &'a Path), CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Err(CommandError::BadArgs(format!(
            "导出文件的扩展名应为 .{ext}"
        )));
    }
    if path.exists() && flag(args, "overwrite") != Some(true) {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    Ok((path_str, path))
}

fn root_of(session: &Session, index: usize) -> Result<TopicKey, CommandError> {
    session
        .doc()
        .sheets()
        .get(index)
        .map(|s| s.root)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))
}

pub(super) fn export_word(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (path_str, path) = destination(args, "docx")?;
    let index = sheet(session, args)?;
    let root = root_of(session, index)?;
    let (bytes, stats) = mm_export::docx(session.doc(), root).map_err(CommandError::BadArgs)?;
    store::write_atomic(path, &bytes)?;
    Ok(json!({
        "path": path_str,
        "topics": stats.topics,
        "skippedTopics": stats.skipped_topics,
        "skippedRichNotes": stats.skipped_rich_notes,
        "unconfirmed": OFFICE_NOTE,
    }))
}

pub(super) fn export_excel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (path_str, path) = destination(args, "xlsx")?;
    let index = sheet(session, args)?;
    let root = root_of(session, index)?;
    let (bytes, stats) = mm_export::xlsx(session.doc(), root).map_err(CommandError::BadArgs)?;
    store::write_atomic(path, &bytes)?;
    Ok(json!({
        "path": path_str,
        "topics": stats.topics,
        "skippedTopics": stats.skipped_topics,
        "skippedRichNotes": stats.skipped_rich_notes,
        "unconfirmed": OFFICE_NOTE,
    }))
}

pub(super) fn export_powerpoint(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (path_str, path) = destination(args, "pptx")?;
    let index = sheet(session, args)?;
    let root = root_of(session, index)?;
    let (bytes, stats) = mm_export::pptx(session.doc(), root).map_err(CommandError::BadArgs)?;
    store::write_atomic(path, &bytes)?;
    Ok(json!({
        "path": path_str,
        "topics": stats.topics,
        "skippedTopics": stats.skipped_topics,
        "skippedRichNotes": stats.skipped_rich_notes,
        "unconfirmed": OFFICE_NOTE,
    }))
}
