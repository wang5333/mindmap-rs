//! 画布级任务设置引擎命令（#238 task.displayInTopic / #239 task.globalSettings /
//! #240 task.workingDays / #241 task.highlight）。
//!
//! 这些命令同时写两个层面：
//! - 原版画布字段（docs/format/02 §1）：`topicTasksDisplay`、`topicTasksCreatorVisibility`、
//!   `nonWorkingDaysSkipping` —— 让真实 .xmind 往返携带语义；
//! - 自定义扩展 `org.xmind.ui.task.settings` / `org.xmind.ui.task.calendar`（本软件 P1 之前
//!   的形态）—— 保持兼容并与排期引擎共用一份解析（task_calc::Calendar）。
//!
//! 工作日历的排期计算在 `task_calc`；导入/导出 ICS 为最小 VEVENT 子集（解析 DTSTART、
//! RRULE 的 FREQ/INTERVAL，写出非工作日例外），超限与损坏文件有明确报错。

use super::fields::{Owner, extension, field, set_extension, set_field, unknown_shape};
use super::task_calc::parse_date;
use super::{Args, flag, sheet, text};
use crate::{CommandError, Session};
use serde_json::{Map, Value, json};

const SETTINGS_PROVIDER: &str = "org.xmind.ui.task.settings";
const CALENDAR_PROVIDER: &str = "org.xmind.ui.task.calendar";
pub(crate) const HIGHLIGHT_PROVIDER: &str = "org.xmind.ui.task.highlight";

/// ICS 文件大小上限（防止畸形输入撑爆会话）。
const ICS_MAX_BYTES: u64 = 1024 * 1024;
/// ICS 事件数量上限。
const ICS_MAX_EVENTS: usize = 2000;

fn read_ext_obj(
    session: &Session,
    owner: Owner,
    provider: &str,
) -> Result<Map<String, Value>, CommandError> {
    match extension(session, owner, provider)? {
        None => Ok(Map::new()),
        Some((_, Value::Object(map))) => Ok(map),
        Some(_) => Err(unknown_shape(provider)),
    }
}

fn commit_ext(
    session: &mut Session,
    owner: Owner,
    provider: &str,
    prev: &Map<String, Value>,
    next: Map<String, Value>,
) -> Result<bool, CommandError> {
    let existed = extension(session, owner, provider)?.is_some();
    if next == *prev && existed {
        return Ok(false);
    }
    set_extension(session, owner, provider, Some(Value::Object(next)))
}

// ---- #238 task.displayInTopic ----

/// `task.displayInTopic`：切换画布上是否在主题中显示任务信息。
///
/// 写原版画布字段 `topicTasksDisplay`（block=显示，none=隐藏）并同步自定义设置扩展；
/// 布局层（tidy.rs）按这两个来源决定是否为带任务的主题输出任务信息行。
pub(super) fn task_display_in_topic(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let prev = read_ext_obj(session, owner, SETTINGS_PROVIDER)?;
    // 兼容旧判定：扩展里 displayInTopic 或原版字段任一明示关闭都算关。
    let legacy_off = prev.get("displayInTopic").and_then(Value::as_bool) == Some(false);
    let field_off =
        field(session, owner, "topicTasksDisplay").and_then(Value::as_str) == Some("none");
    let current = !(legacy_off || field_off);
    let enabled = flag(args, "enabled").unwrap_or(!current);

    let mut next = prev.clone();
    next.insert("displayInTopic".into(), Value::Bool(enabled));
    let changed_ext = commit_ext(session, owner, SETTINGS_PROVIDER, &prev, next)?;
    let changed_field = set_field(
        session,
        owner,
        "topicTasksDisplay",
        (!enabled).then(|| Value::String("none".into())),
    )?;
    Ok(json!({
        "sheetIndex": sheet_idx,
        "enabled": enabled,
        "changed": changed_ext || changed_field,
    }))
}

// ---- #239 task.globalSettings ----

/// `task.globalSettings`：全局任务设置。
///
/// - `skipNonWorkingDays`：写原版 `nonWorkingDaysSkipping`（"skip"），排期引擎真实生效；
/// - `hideCreator`：写原版 `topicTasksCreatorVisibility`（"hidden"），布局任务行隐藏创建者；
/// - `calendar`：项目日历名，记录在设置扩展中。
pub(super) fn task_global_settings(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let skip = flag(args, "skipNonWorkingDays");
    let hide = flag(args, "hideCreator");
    let calendar = text(args, "calendar");
    if skip.is_none() && hide.is_none() && calendar.is_none() {
        return Err(CommandError::BadArgs(
            "skipNonWorkingDays、hideCreator、calendar 至少提供一个".into(),
        ));
    }

    let prev = read_ext_obj(session, owner, SETTINGS_PROVIDER)?;
    let mut next = prev.clone();
    if let Some(skip) = skip {
        next.insert("skipNonWorkingDays".into(), Value::Bool(skip));
    }
    if let Some(hide) = hide {
        next.insert("hideCreator".into(), Value::Bool(hide));
    }
    if let Some(calendar) = calendar {
        let trimmed = calendar.trim();
        if trimmed.is_empty() {
            next.shift_remove("calendar");
        } else {
            next.insert("calendar".into(), Value::String(trimmed.to_string()));
        }
    }
    let changed_ext = commit_ext(session, owner, SETTINGS_PROVIDER, &prev, next.clone())?;

    // 原版画布字段同步。
    let mut changed_field = false;
    if let Some(skip) = skip {
        changed_field |= set_field(
            session,
            owner,
            "nonWorkingDaysSkipping",
            skip.then(|| Value::String("skip".into())),
        )?;
    }
    if let Some(hide) = hide {
        changed_field |= set_field(
            session,
            owner,
            "topicTasksCreatorVisibility",
            hide.then(|| Value::String("hidden".into())),
        )?;
    }
    // 跳过非工作日的开关变化真实生效：沿依赖关系立即重排画布任务。
    if (changed_ext || changed_field) && skip.is_some() {
        super::task::reschedule_sheet(session, sheet_idx)?;
    }
    Ok(json!({
        "sheetIndex": sheet_idx,
        "changed": changed_ext || changed_field,
        "content": Value::Object(next),
    }))
}

// ---- #240 task.workingDays ----

const REPEATS: &[&str] = &["none", "daily", "weekly", "monthly", "yearly"];

/// `task.workingDays`：项目工作日日历。
///
/// - `workingDays`：周工作日数组；支持 1–7（ISO，周一=1）与 0–6（旧版，0=周日）两种写法，
///   统一存为 1–7（对齐原版 defaultWorkingDays）；
/// - `exceptions`：`[{date: YYYY-MM-DD, working: bool, repeat?: none/daily/weekly/monthly/yearly,
///   interval?, rangeStart?, rangeEnd?}]`，每日/每周/每月/每年重复规则真实参与排期推算；
/// - `importIcs`：从 .ics 文件导入非工作日事件（VEVENT DTSTART + RRULE 子集）；
/// - `exportIcs`：把当前日历的非工作日例外保存为 .ics 文件；
/// - `name`：日历名称。
pub(super) fn task_working_days(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let prev = read_ext_obj(session, owner, CALENDAR_PROVIDER)?;
    let mut next = prev.clone();
    let mut imported = 0usize;
    let mut exported = 0usize;

    if let Some(raw) = args.get("workingDays") {
        let arr = raw
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("workingDays 必须是整数数组".into()))?;
        let mut days: Vec<u64> = Vec::new();
        for v in arr {
            let d = v
                .as_u64()
                .ok_or_else(|| CommandError::BadArgs("workingDays 每一项必须是整数".into()))?;
            // 输入沿用旧版自定义编号的 0–6（0=周日），内部统一存 ISO 1–7
            // （对齐原版 defaultWorkingDays 的周一=1 … 周日=7）。
            let iso = match d {
                0 => 7,
                1..=6 => d,
                _ => {
                    return Err(CommandError::BadArgs(format!(
                        "工作日必须是 0–6（0=周日），收到 {d}"
                    )));
                }
            };
            if !days.contains(&iso) {
                days.push(iso);
            }
        }
        days.sort_unstable();
        next.insert(
            "workingDays".into(),
            Value::Array(days.into_iter().map(Value::from).collect()),
        );
    }

    if let Some(raw) = args.get("exceptions") {
        let arr = raw
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("exceptions 必须是对象数组".into()))?;
        let parsed = parse_exceptions(arr)?;
        next.insert("exceptions".into(), Value::Array(parsed));
    }

    if let Some(name) = text(args, "name") {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            next.shift_remove("name");
        } else {
            next.insert("name".into(), Value::String(trimmed.to_string()));
        }
    }

    // ICS 导入：把非工作日事件追加为例外规则。
    if let Some(path) = text(args, "importIcs") {
        let events = parse_ics_file(path)?;
        imported = events.len();
        let mut existing: Vec<Value> = match next.get("exceptions") {
            None => Vec::new(),
            Some(Value::Array(arr)) => arr.clone(),
            Some(_) => return Err(unknown_shape("exceptions")),
        };
        for ev in events {
            let dup = existing.iter().any(|e| {
                e.get("date").and_then(Value::as_str) == Some(ev.date.as_str())
                    && e.get("repeat").and_then(Value::as_str).unwrap_or("none")
                        == ev.repeat.as_str()
            });
            if !dup {
                let mut obj = Map::new();
                obj.insert("date".into(), Value::String(ev.date));
                obj.insert("working".into(), Value::Bool(false));
                if ev.repeat != "none" {
                    obj.insert("repeat".into(), Value::String(ev.repeat));
                }
                if let Some(interval) = ev.interval {
                    obj.insert("interval".into(), Value::from(interval));
                }
                if let Some(count) = ev.count {
                    obj.insert("count".into(), Value::from(count));
                }
                if let Some(until) = ev.until {
                    obj.insert("until".into(), Value::String(until));
                }
                if !ev.exdates.is_empty() {
                    obj.insert(
                        "excludeDates".into(),
                        Value::Array(ev.exdates.into_iter().map(Value::String).collect()),
                    );
                }
                existing.push(Value::Object(obj));
            }
        }
        next.insert("exceptions".into(), Value::Array(existing));
    }

    let changed = commit_ext(session, owner, CALENDAR_PROVIDER, &prev, next.clone())?;
    // 日历变化真实生效：沿依赖关系立即重排画布任务（同一事务，原子可撤销）。
    if changed {
        super::task::reschedule_sheet(session, sheet_idx)?;
    }

    // ICS 导出：把当前（提交后的）非工作日例外写成 .ics。
    if let Some(path) = text(args, "exportIcs") {
        exported = export_ics_file(path, &next)?;
    }

    Ok(json!({
        "sheetIndex": sheet_idx,
        "changed": changed,
        "imported": imported,
        "exported": exported,
        "content": Value::Object(next),
    }))
}

fn parse_exceptions(arr: &[Value]) -> Result<Vec<Value>, CommandError> {
    if arr.len() > 500 {
        return Err(CommandError::BadArgs("例外规则最多 500 条".into()));
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| CommandError::BadArgs("例外规则必须是对象".into()))?;
        let date = obj
            .get("date")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("例外规则需要 date（YYYY-MM-DD）".into()))?;
        if parse_date(date).is_none() {
            return Err(CommandError::BadArgs(format!(
                "日期 {date} 不是合法的 YYYY-MM-DD"
            )));
        }
        let working = obj
            .get("working")
            .and_then(Value::as_bool)
            .ok_or_else(|| CommandError::BadArgs("例外规则需要布尔 working".into()))?;
        let repeat = obj.get("repeat").and_then(Value::as_str).unwrap_or("none");
        if !REPEATS.contains(&repeat) {
            return Err(CommandError::BadArgs(format!(
                "例外规则 repeat 仅支持 {}，收到 {repeat}",
                REPEATS.join("、")
            )));
        }
        let mut entry = Map::new();
        entry.insert("date".into(), Value::String(date.to_string()));
        entry.insert("working".into(), Value::Bool(working));
        if repeat != "none" {
            entry.insert("repeat".into(), Value::String(repeat.to_string()));
        }
        if let Some(interval) = obj.get("interval").and_then(Value::as_u64) {
            if interval == 0 || interval > 100 {
                return Err(CommandError::BadArgs(
                    "interval 必须在 1 到 100 之间".into(),
                ));
            }
            if interval > 1 {
                entry.insert("interval".into(), Value::from(interval));
            }
        }
        for key in ["rangeStart", "rangeEnd", "until"] {
            if let Some(d) = obj.get(key).and_then(Value::as_str) {
                if parse_date(d).is_none() {
                    return Err(CommandError::BadArgs(format!("{key} 日期 {d} 不合法")));
                }
                entry.insert(key.into(), Value::String(d.to_string()));
            }
        }
        if let Some(count) = obj.get("count") {
            let c = count
                .as_u64()
                .filter(|c| (1..=10_000).contains(c))
                .ok_or_else(|| {
                    CommandError::BadArgs("count 必须是 1 到 10000 之间的整数".into())
                })?;
            entry.insert("count".into(), Value::from(c));
        }
        if let Some(excluded) = obj.get("excludeDates") {
            let arr = excluded
                .as_array()
                .ok_or_else(|| CommandError::BadArgs("excludeDates 必须是日期数组".into()))?;
            let mut dates = Vec::with_capacity(arr.len());
            for d in arr {
                let text = d
                    .as_str()
                    .and_then(|t| parse_date(t).map(|_| t.to_string()))
                    .ok_or_else(|| {
                        CommandError::BadArgs("excludeDates 每一项必须是合法的 YYYY-MM-DD".into())
                    })?;
                if !dates.contains(&text) {
                    dates.push(text);
                }
            }
            if !dates.is_empty() {
                entry.insert(
                    "excludeDates".into(),
                    Value::Array(dates.into_iter().map(Value::String).collect()),
                );
            }
        }
        out.push(Value::Object(entry));
    }
    Ok(out)
}

// ---- ICS 子集解析与写出 ----

struct IcsEvent {
    date: String,
    repeat: String,
    interval: Option<u64>,
    count: Option<u64>,
    until: Option<String>,
    exdates: Vec<String>,
}

/// 解析 .ics 文件的 VEVENT 子集：DTSTART;VALUE=DATE 或 DTSTART:yyyymmdd，
/// RRULE:FREQ=DAILY/WEEKLY/MONTHLY/YEARLY;INTERVAL=n。其余字段忽略。
/// 文件超过 1MiB、事件超过 2000 或找不到任何事件时报错。
fn parse_ics_file(path: &str) -> Result<Vec<IcsEvent>, CommandError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| CommandError::BadArgs(format!("打不开日历文件 {path}：{e}")))?;
    if meta.len() > ICS_MAX_BYTES {
        return Err(CommandError::BadArgs(format!(
            "日历文件超过 {}KiB 上限",
            ICS_MAX_BYTES / 1024
        )));
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| CommandError::BadArgs(format!("读取日历文件失败：{e}")))?;
    // 折叠行：以空格/制表符开头的行是上一行的延续（RFC 5545）。
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if let Some(stripped) = line.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(stripped);
            continue;
        }
        lines.push(line.trim_end_matches('\r').to_string());
    }
    if !lines.iter().any(|l| l == "BEGIN:VCALENDAR") {
        return Err(CommandError::BadArgs(
            "这不是合法的 ICS 日历（缺少 BEGIN:VCALENDAR）".into(),
        ));
    }
    // yyyymmdd（可带时间后缀）→ ISO YYYY-MM-DD；非法日历日返回 None。
    fn compact_to_iso(value: &str) -> Option<String> {
        let digits: String = value
            .chars()
            .take(8)
            .filter(|c| c.is_ascii_digit())
            .collect();
        if digits.len() != 8 {
            return None;
        }
        let text = format!("{}-{}-{}", &digits[0..4], &digits[4..6], &digits[6..8]);
        parse_date(&text).map(|_| text)
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut date: Option<String> = None;
    let mut freq: Option<String> = None;
    let mut interval: Option<u64> = None;
    let mut count: Option<u64> = None;
    let mut until: Option<String> = None;
    let mut exdates: Vec<String> = Vec::new();
    for line in &lines {
        if line == "BEGIN:VEVENT" {
            in_event = true;
            date = None;
            freq = None;
            interval = None;
            count = None;
            until = None;
            exdates = Vec::new();
            continue;
        }
        if line == "END:VEVENT" {
            if in_event && let Some(d) = date.take() {
                events.push(IcsEvent {
                    date: d,
                    repeat: freq
                        .as_deref()
                        .map(|f| f.to_ascii_lowercase())
                        .unwrap_or_else(|| "none".into()),
                    interval,
                    count,
                    until: until.clone(),
                    exdates: exdates.clone(),
                });
                if events.len() > ICS_MAX_EVENTS {
                    return Err(CommandError::BadArgs(format!(
                        "日历事件超过 {ICS_MAX_EVENTS} 条上限"
                    )));
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some(rest) = line.strip_prefix("DTSTART") {
            // 形态：DTSTART;VALUE=DATE:20260501 或 DTSTART:20260501T090000
            let Some((_, value)) = rest.split_once(':') else {
                continue;
            };
            if let Some(iso) = compact_to_iso(value) {
                date = Some(iso);
            }
        } else if let Some(rest) = line.strip_prefix("EXDATE") {
            // 形态：EXDATE;VALUE=DATE:20260508 或逗号分隔多值
            let Some((_, value)) = rest.split_once(':') else {
                continue;
            };
            for part in value.split(',') {
                if let Some(iso) = compact_to_iso(part)
                    && !exdates.contains(&iso)
                {
                    exdates.push(iso);
                }
            }
        } else if let Some(rest) = line.strip_prefix("RRULE:") {
            for part in rest.split(';') {
                if let Some(f) = part.strip_prefix("FREQ=") {
                    freq = Some(f.to_string());
                } else if let Some(n) = part.strip_prefix("INTERVAL=") {
                    interval = n.parse::<u64>().ok().filter(|v| (1..=100).contains(v));
                } else if let Some(n) = part.strip_prefix("COUNT=") {
                    count = n.parse::<u64>().ok().filter(|v| (1..=10_000).contains(v));
                } else if let Some(u) = part.strip_prefix("UNTIL=") {
                    until = compact_to_iso(u);
                }
            }
        }
    }
    if events.is_empty() {
        return Err(CommandError::BadArgs(
            "日历文件里没有任何可识别的 VEVENT 事件".into(),
        ));
    }
    // 只保留支持的频率。
    Ok(events
        .into_iter()
        .map(|mut ev| {
            if !REPEATS.contains(&ev.repeat.as_str()) {
                ev.repeat = "none".into();
                ev.interval = None;
            }
            // 不重复的事件没有序列可言，丢弃高级参数避免误导排期。
            if ev.repeat == "none" {
                ev.interval = None;
                ev.count = None;
                ev.until = None;
            }
            ev
        })
        .collect())
}

/// 把非工作日例外写成最小 ICS 日历。返回写出的事件数。
fn export_ics_file(path: &str, calendar: &Map<String, Value>) -> Result<usize, CommandError> {
    let mut events: Vec<String> = Vec::new();
    let empty = Vec::new();
    let arr = calendar
        .get("exceptions")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    for exc in arr {
        if exc.get("working").and_then(Value::as_bool) != Some(false) {
            continue;
        }
        let Some(date) = exc.get("date").and_then(Value::as_str) else {
            continue;
        };
        if parse_date(date).is_none() {
            continue;
        }
        let compact = date.replace('-', "");
        let mut lines = vec![
            "BEGIN:VEVENT".to_string(),
            format!("UID:mm-{}-{compact}", events.len()),
            format!("DTSTART;VALUE=DATE:{compact}"),
            format!("SUMMARY:非工作日 {date}"),
        ];
        let repeat = exc.get("repeat").and_then(Value::as_str).unwrap_or("none");
        if repeat != "none" {
            let freq = match repeat {
                "daily" => "DAILY",
                "weekly" => "WEEKLY",
                "monthly" => "MONTHLY",
                "yearly" => "YEARLY",
                _ => "",
            };
            if !freq.is_empty() {
                let interval = exc.get("interval").and_then(Value::as_u64).unwrap_or(1);
                let mut rrule = format!("RRULE:FREQ={freq};INTERVAL={interval}");
                if let Some(count) = exc.get("count").and_then(Value::as_u64) {
                    rrule.push_str(&format!(";COUNT={count}"));
                }
                if let Some(until) = exc.get("until").and_then(Value::as_str) {
                    rrule.push_str(&format!(";UNTIL={}", until.replace('-', "")));
                }
                lines.push(rrule);
            }
        }
        // EXDATE 是独立属性行（不属于 RRULE），逗号合并多值。
        if let Some(excluded) = exc.get("excludeDates").and_then(Value::as_array) {
            let dates: Vec<String> = excluded
                .iter()
                .filter_map(Value::as_str)
                .map(|d| d.replace('-', ""))
                .collect();
            if !dates.is_empty() {
                lines.push(format!("EXDATE;VALUE=DATE:{}", dates.join(",")));
            }
        }
        lines.push("END:VEVENT".to_string());
        events.push(lines.join("\r\n"));
    }
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//mindmap-rs//working-days//CN\r\n",
    );
    for ev in &events {
        out.push_str(ev);
        out.push_str("\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    std::fs::write(path, out).map_err(|e| CommandError::BadArgs(format!("写出日历失败：{e}")))?;
    Ok(events.len())
}

// ---- #241 task.highlight ----

/// `task.highlight`：突出已完成/未完成的任务或待办。
///
/// 把匹配集合真实写进画布扩展 `org.xmind.ui.task.highlight`（样式标记随文件往返，
/// 布局层据此为命中主题输出 `highlighted`，导出层画高亮光圈）；`clear: true` 清除高亮。
/// 取消态是独立第三态，done/todo 过滤器都不命中它。
pub(super) fn task_highlight(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let filter = text(args, "filter").unwrap_or("done");
    if !["done", "todo", "all"].contains(&filter) {
        return Err(CommandError::BadArgs(format!(
            "filter 仅支持 done、todo、all，收到 {filter}"
        )));
    }
    let owner = Owner::Sheet(sheet_idx);
    if flag(args, "clear") == Some(true) {
        let changed = set_extension(session, owner, HIGHLIGHT_PROVIDER, None)?;
        return Ok(json!({
            "sheetIndex": sheet_idx,
            "cleared": true,
            "changed": changed,
            "topics": [],
        }));
    }

    // 复用 task.rs 的筛选逻辑：扫描画布匹配主题。
    let matched = super::task::highlight_matches(session, sheet_idx, filter)?;
    // 写入画布扩展（Effect::Edit 事务，可撤销；同时返回值保持一致）。
    let content = json!({
        "filter": filter,
        "topics": matched,
    });
    let changed = set_extension(session, owner, HIGHLIGHT_PROVIDER, Some(content))?;
    Ok(json!({
        "sheetIndex": sheet_idx,
        "filter": filter,
        "topics": matched,
        "marked": true,
        "changed": changed,
    }))
}
