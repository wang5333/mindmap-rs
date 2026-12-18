//! Office 文档导出：Word（export.word）、Excel（export.excel）与 PowerPoint。
//!
//! 写法为本软件自定、未经原版确认。只导出普通子主题的标题和纯文本备注。

use super::*;

const OFFICE_NOTE: &str = "写法为本软件自定、未经原版确认：只导出普通子主题的标题和纯文本备注";

fn destination<'a>(args: &'a Args, ext: &str) -> Result<(&'a str, &'a Path, bool), CommandError> {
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
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    Ok((path_str, path, overwrite))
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
    export_word_with(session, args, || {})
}

fn export_word_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let (path_str, path, overwrite) = destination(args, "docx")?;
    let index = sheet(session, args)?;
    let root = root_of(session, index)?;
    let (bytes, stats) = mm_export::docx(session.doc(), root).map_err(CommandError::BadArgs)?;
    before_write();
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "topics": stats.topics,
        "skippedTopics": stats.skipped_topics,
        "skippedRichNotes": stats.skipped_rich_notes,
        "unconfirmed": OFFICE_NOTE,
    }))
}

pub(super) fn export_excel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_excel_with(session, args, || {})
}

fn export_excel_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let (path_str, path, overwrite) = destination(args, "xlsx")?;
    let index = sheet(session, args)?;
    let root = root_of(session, index)?;
    let (bytes, stats) = mm_export::xlsx(session.doc(), root).map_err(CommandError::BadArgs)?;
    before_write();
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "topics": stats.topics,
        "skippedTopics": stats.skipped_topics,
        "skippedRichNotes": stats.skipped_rich_notes,
        "unconfirmed": OFFICE_NOTE,
    }))
}

pub(super) fn export_powerpoint(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_powerpoint_with(session, args, || {})
}

fn export_powerpoint_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let (path_str, path, overwrite) = destination(args, "pptx")?;
    let index = sheet(session, args)?;
    // 演说页序列：与 export.pdf content=pitch 同一套 pitch_pages（先序、每主题一页）。
    let pages = mm_export::pitch_pages(session.doc(), index);
    if pages.is_empty() {
        return Err(CommandError::BadArgs("没有可导出的演说页面".into()));
    }
    let (layout, _) = super::export_helpers::layout_with_adornments(session, index)?;
    let bytes = mm_export::pptx_pitch(&pages, &layout.background.to_hex())
        .map_err(CommandError::BadArgs)?;
    before_write();
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "slides": pages.len(),
        "topics": pages.len(),
        "unconfirmed": OFFICE_NOTE,
    }))
}

// ---- 任务导出 ----

const TASK_NOTE: &str = "写法为本软件自定、未经原版确认：只导出带有效 task 扩展（有 status 或 progress）的主题，时间为 UTC 的毫秒时间戳换算成日期";

fn task_content(t: &mm_model::Topic) -> Option<&Value> {
    t.extra
        .get("extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
        .and_then(|e| e.get("content"))
}

/// 毫秒时间戳写成 UTC 的 YYYY-MM-DD。
fn ms_to_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let (y, m) = if m <= 2 { (y + 1, m) } else { (y, m) };
    format!("{y:04}-{m:02}-{d:02}")
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn assignees_text(content: &Value) -> String {
    match content.get("assignees") {
        Some(Value::Array(list)) => list
            .iter()
            .map(|v| match v {
                Value::Object(o) => o
                    .get("name")
                    .or_else(|| o.get("id"))
                    .map(value_text)
                    .unwrap_or_default(),
                other => value_text(other),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Some(other) => value_text(other),
        None => String::new(),
    }
}

fn task_rows(session: &Session) -> Vec<Vec<String>> {
    let mut rows = vec![vec![
        "画布".to_string(),
        "主题".to_string(),
        "状态".to_string(),
        "进度".to_string(),
        "优先级".to_string(),
        "开始".to_string(),
        "截止".to_string(),
        "时长(天)".to_string(),
        "负责人".to_string(),
    ]];
    let doc = session.doc();
    for (si, sheet) in doc.sheets().iter().enumerate() {
        let sheet_name = sheet.title.clone().unwrap_or_default();
        let mut stack = vec![sheet.root];
        while let Some(key) = stack.pop() {
            let Some(t) = doc.topic(key) else { continue };
            for &child in t.children().iter().rev() {
                stack.push(child);
            }
            let Some(content) = task_content(t) else {
                continue;
            };
            let status = content
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let progress = content.get("progress").and_then(Value::as_f64);
            if status.is_empty() && progress.is_none() {
                continue;
            }
            let progress_text = progress.map_or(String::new(), |p| format!("{:.0}%", p * 100.0));
            let priority = content.get("priority").map(value_text).unwrap_or_default();
            let start = content.get("start").and_then(Value::as_i64).map(ms_to_date);
            let due = content.get("due").and_then(Value::as_i64).map(ms_to_date);
            let duration = content
                .get("duration")
                .and_then(Value::as_f64)
                .map(|ms| format!("{:.1}", ms / 86_400_000.0));
            rows.push(vec![
                format!("{}:{}", si, sheet_name),
                t.title_str().to_string(),
                status,
                progress_text,
                priority,
                start.unwrap_or_default(),
                due.unwrap_or_default(),
                duration.unwrap_or_default(),
                assignees_text(content),
            ]);
        }
    }
    rows
}

pub(super) fn export_task_excel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_task_excel_with(session, args, || {})
}

fn export_task_excel_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let (path_str, path, overwrite) = destination(args, "xlsx")?;
    let rows = task_rows(session);
    let tasks = rows.len().saturating_sub(1);
    let bytes = mm_export::xlsx_table(&rows).map_err(CommandError::BadArgs)?;
    before_write();
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "tasks": tasks,
        "unconfirmed": TASK_NOTE,
    }))
}

const ICS_NOTE: &str = "写法为本软件自定、未经原版确认：导出带有效 task 扩展的主题为 RFC 5545 iCalendar（.ics）VTODO 条目，日期按 UTC 毫秒时间戳换算";

fn ics_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {}
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

fn ms_to_ics_date(ms: i64) -> String {
    ms_to_date(ms).replace('-', "")
}

pub(super) fn export_task_calendar(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    export_task_calendar_with(session, args, || {})
}

fn export_task_calendar_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let (path_str, path, overwrite) = destination(args, "ics")?;
    let mut ics =
        String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//mindmap-rs//Task Export//EN\r\n");
    let mut tasks = 0usize;
    let doc = session.doc();
    for (si, sheet) in doc.sheets().iter().enumerate() {
        let mut stack = vec![sheet.root];
        while let Some(key) = stack.pop() {
            let Some(t) = doc.topic(key) else { continue };
            for &child in t.children().iter().rev() {
                stack.push(child);
            }
            let Some(content) = task_content(t) else {
                continue;
            };
            let status = content
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let progress = content.get("progress").and_then(Value::as_f64);
            if status.is_empty() && progress.is_none() {
                continue;
            }
            tasks += 1;
            ics.push_str("BEGIN:VTODO\r\n");
            ics.push_str(&format!("UID:{}@mindmap-rs\r\n", ics_escape(&t.id)));
            ics.push_str(&format!("SUMMARY:{}\r\n", ics_escape(t.title_str())));
            let ics_status = match status {
                "done" => "COMPLETED",
                "doing" | "in-progress" => "IN-PROCESS",
                "cancelled" | "canceled" => "CANCELLED",
                _ => "NEEDS-ACTION",
            };
            ics.push_str(&format!("STATUS:{ics_status}\r\n"));
            if let Some(p) = progress {
                let pct = (p * 100.0).round().clamp(0.0, 100.0) as u32;
                ics.push_str(&format!("PERCENT-COMPLETE:{pct}\r\n"));
            }
            if let Some(start) = content.get("start").and_then(Value::as_i64) {
                ics.push_str(&format!("DTSTART;VALUE=DATE:{}\r\n", ms_to_ics_date(start)));
            }
            if let Some(due) = content.get("due").and_then(Value::as_i64) {
                ics.push_str(&format!("DUE;VALUE=DATE:{}\r\n", ms_to_ics_date(due)));
            }
            let assignees = assignees_text(content);
            if !assignees.is_empty() {
                ics.push_str(&format!(
                    "DESCRIPTION:Sheet {si}; Assignees: {}\r\n",
                    ics_escape(&assignees)
                ));
            }
            ics.push_str("END:VTODO\r\n");
        }
    }
    ics.push_str("END:VCALENDAR\r\n");
    before_write();
    write_export(path, ics.as_bytes(), overwrite)?;
    Ok(json!({
        "path": path_str,
        "tasks": tasks,
        "unconfirmed": ICS_NOTE,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mm-office-race-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    type ExportWithHook = fn(&mut Session, &Args, Box<dyn FnOnce()>) -> Result<Value, CommandError>;

    fn assert_refuses_concurrent_target(tag: &str, filename: &str, run: ExportWithHook) {
        let dir = temp_dir(tag);
        let path = dir.join(filename);
        let marker = b"KEEP-EXISTING-OFFICE-MARKER";
        let mut session = Session::blank_seeded(1);
        let mut args = Args::new();
        args.insert("path".into(), json!(path.to_str().expect("utf8 path")));

        let path_clone = path.clone();
        let err = run(
            &mut session,
            &args,
            Box::new(move || {
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path_clone)
                    .expect("受控同步点独占创建标记文件");
                f.write_all(marker).expect("写入标记内容");
            }),
        )
        .expect_err("未授权覆盖时，落盘前并发创建的目标必须被拒绝");

        assert!(
            matches!(err, CommandError::BadArgs(_)),
            "{tag} 预期 BadArgs，实际：{err:?}"
        );
        assert_eq!(
            fs::read(&path).expect("读取标记文件"),
            marker,
            "{tag} 标记文件内容必须保持不变"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_office_refuses_concurrently_created_target_without_overwrite() {
        assert_refuses_concurrent_target("word", "out.docx", export_word_with);
        assert_refuses_concurrent_target("excel", "out.xlsx", export_excel_with);
        assert_refuses_concurrent_target("pptx", "out.pptx", export_powerpoint_with);
        assert_refuses_concurrent_target("task-excel", "tasks.xlsx", export_task_excel_with);
        assert_refuses_concurrent_target("task-ics", "tasks.ics", export_task_calendar_with);
    }
}
