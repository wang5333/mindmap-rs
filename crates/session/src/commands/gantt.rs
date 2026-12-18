//! 甘特图引擎命令（Module E）：
//! - 视图与导航：`gantt.open`、`gantt.columns`、`gantt.navigate`
//! - 任务编辑：`gantt.edit`、`gantt.quickEditDuration`、`gantt.quickEditStart`、`gantt.editByPanel`
//! - 串联与汇总：`gantt.linkTasks`、`gantt.summaryTask`
//! - 导出：`gantt.exportPdf`

use super::fields::{Owner, extension, set_extension, unknown_shape};
use super::{Args, flag, id_of, index, required_topic, sheet, text, write_export};
use crate::{CommandError, Session};
use mm_export::{PdfImagePage, pdf_from_jpegs, text_image_page};
use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};
use std::path::Path;

const TASK_PROVIDER: &str = "org.xmind.ui.task";

const VALID_COLUMNS: &[&str] = &[
    "title",
    "start",
    "due",
    "duration",
    "progress",
    "priority",
    "assignees",
    "status",
    "dependencies",
];

const VALID_DEP_TYPES: &[&str] = &["FS", "SS", "FF", "SF"];
const VALID_STATUSES: &[&str] = &["todo", "done", "cancelled"];

fn read_task_map(
    session: &Session,
    key: TopicKey,
) -> Result<Option<Map<String, Value>>, CommandError> {
    match extension(session, Owner::Topic(key), TASK_PROVIDER)? {
        None => Ok(None),
        Some((_, Value::Object(map))) => Ok(Some(map)),
        Some(_) => Err(unknown_shape(TASK_PROVIDER)),
    }
}

fn opt_u64(args: &Args, name: &str) -> Result<Option<u64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是非负整数"))),
    }
}

fn opt_i64(args: &Args, name: &str) -> Result<Option<i64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_i64()
            .or_else(|| {
                v.as_f64()
                    .filter(|n| n.is_finite() && n.fract() == 0.0)
                    .map(|n| n as i64)
            })
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是整数"))),
    }
}

fn opt_f64(args: &Args, name: &str) -> Result<Option<f64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是有限数字"))),
    }
}

fn collect_gantt_rows(session: &Session, sheet_idx: usize) -> Vec<Value> {
    let doc = session.doc();
    let Some(page) = doc.sheets().get(sheet_idx) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut stack = vec![(page.root, 0usize)];
    while let Some((key, depth)) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        if let Ok(Some(task)) = read_task_map(session, key) {
            rows.push(json!({
                "topic": topic.id,
                "title": topic.title_str(),
                "depth": depth,
                "status": task.get("status").cloned().unwrap_or(Value::Null),
                "start": task.get("start").cloned().unwrap_or(Value::Null),
                "due": task.get("due").cloned().unwrap_or(Value::Null),
                "duration": task.get("duration").cloned().unwrap_or(Value::Null),
                "progress": task.get("progress").cloned().unwrap_or(Value::Null),
                "priority": task.get("priority").cloned().unwrap_or(Value::Null),
                "assignees": task.get("assignees").cloned().unwrap_or_else(|| json!([])),
                "dependencies": task.get("dependencies").cloned().unwrap_or_else(|| json!([])),
                "summary": task.get("summary").and_then(Value::as_bool).unwrap_or(false),
            }));
        }
        for &child in topic.children().iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    rows
}

/// 甘特视图模型：时间轴刻度、行、任务条几何与依赖连线 JSON。
/// 几何与 `gantt.exportImage`/`gantt.exportPdf` 的渲染器共享 `resolve_gantt_scale`，
/// 保证引擎回报的数据模型和导出画面完全一致。
fn gantt_view_model(session: &Session, sheet_idx: usize) -> Value {
    const TABLE_W: f64 = 340.0;
    const ROW_H: f64 = 36.0;
    const HEADER_H: f64 = 78.0;
    let tasks = super::tools_ext::collect_gantt_tasks(session, sheet_idx);
    let scale = mm_export::resolve_gantt_scale(&tasks);
    let origin_ms = scale.min_day * 86_400_000;
    let ms_to_x =
        |ms: i64| -> f64 { TABLE_W + ((ms - origin_ms) as f64 / 86_400_000.0) * scale.day_px };

    // 刻度：每个 tick 一天，给出日期与 x 坐标。
    let mut ticks = Vec::new();
    let mut day = scale.min_day;
    while day <= scale.max_day {
        let (y, m, d) = mm_export::gantt_civil_from_days(day);
        ticks.push(json!({
            "date": format!("{y:04}-{m:02}-{d:02}"),
            "x": (TABLE_W + (day - scale.min_day) as f64 * scale.day_px * 10.0).round() / 10.0,
        }));
        day += scale.tick_step;
    }

    // 行与条：每任务一行，条的真实 x/宽按毫秒映射。
    let mut bars = Vec::with_capacity(tasks.len());
    let mut rows = Vec::with_capacity(tasks.len());
    let mut bar_x: std::collections::HashMap<&str, (f64, f64, f64)> =
        std::collections::HashMap::new();
    for (i, (task, &(start_ms, due_ms))) in tasks.iter().zip(scale.resolved.iter()).enumerate() {
        let row_y = HEADER_H + i as f64 * ROW_H;
        let x1 = ms_to_x(start_ms).max(TABLE_W + 2.0);
        let x2 = ms_to_x(due_ms).max(x1 + 10.0);
        let mid_y = row_y + 9.0 + 9.0;
        bar_x.insert(task.id.as_str(), (x1, x2, mid_y));
        bars.push(json!({
            "id": task.id,
            "row": i,
            "x": (x1 * 10.0).round() / 10.0,
            "width": ((x2 - x1).max(10.0) * 10.0).round() / 10.0,
            "startMs": start_ms,
            "dueMs": due_ms,
            "progress": task.progress,
            "status": task.status,
            "summary": task.summary,
        }));
        rows.push(json!({
            "topic": task.id,
            "title": task.title,
            "depth": task.depth,
            "row": i,
            "y": (row_y * 10.0).round() / 10.0,
        }));
    }

    // 依赖连线：前置任务条 → 后继任务条的端点几何（FS 端到起，SS 起到起等）。
    let mut links = Vec::new();
    for task in &tasks {
        let Some(&(tx1, tx2, ty)) = bar_x.get(task.id.as_str()) else {
            continue;
        };
        for (pred_id, dep_type) in &task.dependencies {
            let Some(&(px1, px2, py)) = bar_x.get(pred_id.as_str()) else {
                continue;
            };
            let (from_x, to_x) = match dep_type.as_str() {
                "SS" => (px1, tx1),
                "FF" => (px2, tx2),
                "SF" => (px1, tx2),
                _ => (px2, tx1), // FS 默认
            };
            links.push(json!({
                "from": pred_id,
                "to": task.id,
                "type": dep_type,
                "fromX": (from_x * 10.0).round() / 10.0,
                "fromY": (py * 10.0).round() / 10.0,
                "toX": (to_x * 10.0).round() / 10.0,
                "toY": (ty * 10.0).round() / 10.0,
            }));
        }
    }

    json!({
        "scale": {
            "minDay": scale.min_day,
            "maxDay": scale.max_day,
            "dayPx": (scale.day_px * 100.0).round() / 100.0,
            "tickStep": scale.tick_step,
            "tableWidth": TABLE_W,
            "rowHeight": ROW_H,
        },
        "ticks": ticks,
        "rows": rows,
        "bars": bars,
        "dependencies": links,
    })
}

fn apply_task_common_fields(
    map: &mut Map<String, Value>,
    args: &Args,
) -> Result<bool, CommandError> {
    let mut touched = false;
    if let Some(start) = opt_u64(args, "start")? {
        map.insert("start".into(), json!(start));
        touched = true;
    }
    if let Some(due) = opt_u64(args, "due")? {
        map.insert("due".into(), json!(due));
        touched = true;
    }
    if let Some(duration) = opt_u64(args, "duration")? {
        map.insert("duration".into(), json!(duration));
        touched = true;
    }
    if let Some(progress) = opt_f64(args, "progress")? {
        if !(0.0..=100.0).contains(&progress) {
            return Err(CommandError::BadArgs(
                "progress 必须在 0 到 100 之间".into(),
            ));
        }
        map.insert("progress".into(), json!(progress / 100.0));
        touched = true;
    }
    if let Some(priority) = index(args, "priority") {
        if priority > 9 {
            return Err(CommandError::BadArgs("priority 必须在 0 到 9 之间".into()));
        }
        map.insert("priority".into(), json!(priority));
        touched = true;
    }
    if let Some(status) = text(args, "status") {
        if !VALID_STATUSES.contains(&status) {
            return Err(CommandError::BadArgs(format!(
                "status 仅支持 {}，收到 {status}",
                VALID_STATUSES.join("、")
            )));
        }
        map.insert("status".into(), Value::String(status.to_string()));
        touched = true;
    }
    if let (Some(s), Some(d)) = (
        map.get("start").and_then(Value::as_u64),
        map.get("due").and_then(Value::as_u64),
    ) && s > d
    {
        return Err(CommandError::BadArgs("开始时间不能晚于截止时间".into()));
    }
    Ok(touched)
}

/// 1. `gantt.open`：打开或关闭甘特图视图，并返回当前画布的任务行。
pub(super) fn open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let enabled = flag(args, "enabled").unwrap_or(!session.view.gantt_open);
    session.view.gantt_open = enabled;
    let rows = collect_gantt_rows(session, sheet_idx);
    Ok(json!({
        "enabled": enabled,
        "sheetIndex": sheet_idx,
        "columns": session.view.gantt_columns,
        "rows": rows,
        "view": gantt_view_model(session, sheet_idx),
    }))
}

/// 2. `gantt.columns`：查询或设置甘特图可见列顺序。
pub(super) fn columns(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Some(raw) = args.get("columns") {
        let arr = raw
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("columns 必须是列名字符串数组".into()))?;
        if arr.is_empty() {
            return Err(CommandError::BadArgs("columns 至少需要保留一列".into()));
        }
        let mut next: Vec<&'static str> = Vec::with_capacity(arr.len());
        for item in arr {
            let col_str = item
                .as_str()
                .ok_or_else(|| CommandError::BadArgs("columns 每项必须是字符串".into()))?;
            let matched = VALID_COLUMNS
                .iter()
                .copied()
                .find(|&c| c == col_str)
                .ok_or_else(|| {
                    CommandError::BadArgs(format!(
                        "未知甘特图列 {col_str}，可用：{}",
                        VALID_COLUMNS.join("、")
                    ))
                })?;
            if !next.contains(&matched) {
                next.push(matched);
            }
        }
        session.view.gantt_columns = next;
    }
    Ok(json!({
        "columns": session.view.gantt_columns,
        "available": VALID_COLUMNS,
    }))
}

/// 3. `gantt.navigate`：在甘特图单元格网格中移动焦点或全选任务行。
pub(super) fn navigate(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let rows = collect_gantt_rows(session, sheet_idx);
    let cols = &session.view.gantt_columns;
    let total_rows = rows.len();

    if flag(args, "selectAll") == Some(true) {
        let selected: Vec<Value> = rows.iter().map(|r| r["topic"].clone()).collect();
        return Ok(json!({
            "sheetIndex": sheet_idx,
            "selectAll": true,
            "totalRows": total_rows,
            "selectedTopics": selected,
        }));
    }

    if total_rows == 0 {
        return Ok(json!({
            "sheetIndex": sheet_idx,
            "row": Value::Null,
            "column": cols.first().copied(),
            "topic": Value::Null,
            "totalRows": 0,
            "selectedTopics": [],
        }));
    }

    let mut row = index(args, "row").unwrap_or(0);
    if row >= total_rows {
        return Err(CommandError::BadArgs(format!(
            "行号 {row} 越界，当前共有 {total_rows} 个任务"
        )));
    }
    let mut col_idx = match text(args, "column") {
        None => 0,
        Some(c) => cols
            .iter()
            .position(|&x| x == c)
            .ok_or_else(|| CommandError::BadArgs(format!("列 {c} 不在当前甘特图可见列中")))?,
    };

    if let Some(dir) = text(args, "direction") {
        match dir {
            "up" => row = row.saturating_sub(1),
            "down" => row = (row + 1).min(total_rows - 1),
            "left" => col_idx = col_idx.saturating_sub(1),
            "right" => col_idx = (col_idx + 1).min(cols.len().saturating_sub(1)),
            other => {
                return Err(CommandError::BadArgs(format!(
                    "direction 仅支持 up/down/left/right，收到 {other}"
                )));
            }
        }
    }

    let topic_id = rows[row]["topic"].clone();
    Ok(json!({
        "sheetIndex": sheet_idx,
        "row": row,
        "column": cols.get(col_idx).copied(),
        "topic": topic_id.clone(),
        "totalRows": total_rows,
        "selectedTopics": [topic_id],
    }))
}

/// 4. `gantt.edit`：在甘特图中编辑任务（标题、日期、时长、进度、优先级、状态）。
pub(super) fn edit(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let new_title = text(args, "title");

    let mut map = read_task_map(session, key)?.unwrap_or_else(|| {
        let mut m = Map::new();
        m.insert("status".into(), Value::String("todo".into()));
        m
    });
    let prev_map = map.clone();
    let task_touched = apply_task_common_fields(&mut map, args)?;

    if new_title.is_none() && !task_touched {
        return Err(CommandError::BadArgs(
            "至少提供一个要编辑的字段（title/start/due/duration/progress/priority/status）".into(),
        ));
    }

    let mut changed = false;
    if let Some(t) = new_title {
        let cur = session
            .doc()
            .topic(key)
            .map(|n| n.title_str().to_string())
            .unwrap_or_default();
        if cur != t {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(t.to_string()),
            })?;
            changed = true;
        }
    }
    if task_touched
        && (map != prev_map || extension(session, Owner::Topic(key), TASK_PROVIDER)?.is_none())
    {
        changed |= set_extension(
            session,
            Owner::Topic(key),
            TASK_PROVIDER,
            Some(Value::Object(map.clone())),
        )?;
    }

    let sheet_idx = session.doc().sheet_of(key).unwrap_or(0);
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "task": Value::Object(map),
        "view": gantt_view_model(session, sheet_idx),
    }))
}

/// 5. `gantt.quickEditDuration`：拖动或快速调整任务时长（支持绝对值 `duration` 或增量 `delta`）。
pub(super) fn quick_edit_duration(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let abs_dur = opt_u64(args, "duration")?;
    let delta = opt_i64(args, "delta")?;
    if abs_dur.is_some() == delta.is_some() {
        return Err(CommandError::BadArgs(
            "duration 和 delta 必须且只能提供一个".into(),
        ));
    }

    let mut map = read_task_map(session, key)?
        .ok_or_else(|| CommandError::BadArgs("该主题还没有任务".into()))?;
    let current = map.get("duration").and_then(Value::as_u64).unwrap_or(0);
    let next_dur = if let Some(d) = abs_dur {
        d
    } else {
        let d = delta.unwrap_or(0);
        let computed = (current as i128) + i128::from(d);
        if computed < 0 {
            return Err(CommandError::BadArgs("调整后的任务时长不能为负数".into()));
        }
        u64::try_from(computed).map_err(|_| CommandError::BadArgs("任务时长超出范围".into()))?
    };

    map.insert("duration".into(), json!(next_dur));
    if let Some(start) = map.get("start").and_then(Value::as_u64) {
        let new_due = start
            .checked_add(next_dur)
            .ok_or_else(|| CommandError::BadArgs("截止时间溢出".into()))?;
        map.insert("due".into(), json!(new_due));
    }

    let next_val = Value::Object(map);
    let changed = set_extension(
        session,
        Owner::Topic(key),
        TASK_PROVIDER,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "duration": next_dur,
        "changed": changed,
        "task": next_val,
    }))
}

/// 6. `gantt.quickEditStart`：拖动或快速调整任务开始时间（支持绝对值 `start` 或平移 `delta`，同步联动截止时间）。
pub(super) fn quick_edit_start(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let abs_start = opt_u64(args, "start")?;
    let delta = opt_i64(args, "delta")?;
    if abs_start.is_some() == delta.is_some() {
        return Err(CommandError::BadArgs(
            "start 和 delta 必须且只能提供一个".into(),
        ));
    }

    let mut map = read_task_map(session, key)?
        .ok_or_else(|| CommandError::BadArgs("该主题还没有任务".into()))?;
    let old_start = map.get("start").and_then(Value::as_u64);
    let next_start = if let Some(s) = abs_start {
        s
    } else {
        let base = old_start
            .ok_or_else(|| CommandError::BadArgs("该任务没有开始时间，无法按 delta 平移".into()))?;
        let d = delta.unwrap_or(0);
        let computed = (base as i128) + i128::from(d);
        if computed < 0 {
            return Err(CommandError::BadArgs("平移后的开始时间不能为负数".into()));
        }
        u64::try_from(computed).map_err(|_| CommandError::BadArgs("开始时间超出范围".into()))?
    };

    map.insert("start".into(), json!(next_start));
    if let Some(dur) = map.get("duration").and_then(Value::as_u64) {
        let new_due = next_start
            .checked_add(dur)
            .ok_or_else(|| CommandError::BadArgs("截止时间溢出".into()))?;
        map.insert("due".into(), json!(new_due));
    } else if let (Some(prev_s), Some(prev_d)) = (old_start, map.get("due").and_then(Value::as_u64))
    {
        let span = prev_d.saturating_sub(prev_s);
        let new_due = next_start
            .checked_add(span)
            .ok_or_else(|| CommandError::BadArgs("截止时间溢出".into()))?;
        map.insert("due".into(), json!(new_due));
    }

    let next_val = Value::Object(map);
    let changed = set_extension(
        session,
        Owner::Topic(key),
        TASK_PROVIDER,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "start": next_start,
        "changed": changed,
        "task": next_val,
    }))
}

/// 7. `gantt.editByPanel`：通过右侧任务面板一次性编辑完整任务字段（含负责人与依赖）。
pub(super) fn edit_by_panel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let new_title = text(args, "title");
    let assignees_arg = args.get("assignees");
    let deps_arg = args.get("dependencies");

    let mut map = read_task_map(session, key)?.unwrap_or_else(|| {
        let mut m = Map::new();
        m.insert("status".into(), Value::String("todo".into()));
        m
    });
    let prev_map = map.clone();
    let mut touched = apply_task_common_fields(&mut map, args)?;

    if let Some(raw) = assignees_arg {
        let arr = raw
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("assignees 必须是字符串数组".into()))?;
        let mut list = Vec::with_capacity(arr.len());
        for item in arr {
            let name = item
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("assignees 成员必须是非空字符串".into()))?;
            if !list.iter().any(|x| x == name) {
                list.push(name.to_string());
            }
        }
        if list.is_empty() {
            map.shift_remove("assignees");
        } else {
            map.insert(
                "assignees".into(),
                Value::Array(list.into_iter().map(Value::String).collect()),
            );
        }
        touched = true;
    }

    if let Some(raw) = deps_arg {
        let arr = raw
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("dependencies 必须是依赖对象数组".into()))?;
        let self_id = id_of(session, key);
        let mut parsed = Vec::with_capacity(arr.len());
        for item in arr {
            let obj = item
                .as_object()
                .ok_or_else(|| CommandError::BadArgs("dependencies 每项必须是对象".into()))?;
            let dep_id = obj
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("依赖项缺少 id".into()))?;
            if dep_id == self_id {
                return Err(CommandError::BadArgs("任务不能依赖自身".into()));
            }
            if session.doc().find(dep_id).is_none() {
                return Err(CommandError::BadArgs(format!(
                    "找不到前置任务主题 {dep_id}"
                )));
            }
            let dep_type = obj.get("type").and_then(Value::as_str).unwrap_or("FS");
            if !VALID_DEP_TYPES.contains(&dep_type) {
                return Err(CommandError::BadArgs(format!(
                    "依赖类型仅支持 {}，收到 {dep_type}",
                    VALID_DEP_TYPES.join("、")
                )));
            }
            parsed.push(json!({ "id": dep_id, "type": dep_type }));
        }
        if parsed.is_empty() {
            map.shift_remove("dependencies");
        } else {
            map.insert("dependencies".into(), Value::Array(parsed));
        }
        touched = true;
    }

    if new_title.is_none() && !touched {
        return Err(CommandError::BadArgs("至少提供一个要编辑的面板字段".into()));
    }

    let mut changed = false;
    if let Some(t) = new_title {
        let cur = session
            .doc()
            .topic(key)
            .map(|n| n.title_str().to_string())
            .unwrap_or_default();
        if cur != t {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(t.to_string()),
            })?;
            changed = true;
        }
    }
    if touched
        && (map != prev_map || extension(session, Owner::Topic(key), TASK_PROVIDER)?.is_none())
    {
        changed |= set_extension(
            session,
            Owner::Topic(key),
            TASK_PROVIDER,
            Some(Value::Object(map.clone())),
        )?;
    }

    let sheet_idx = session.doc().sheet_of(key).unwrap_or(0);
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "task": Value::Object(map),
        "view": gantt_view_model(session, sheet_idx),
    }))
}

/// 8. `gantt.linkTasks`：在甘特图中串联或解除两个任务的依赖关系（FS/SS/FF/SF）。
pub(super) fn link_tasks(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let from = required_topic(session, args, "from")?;
    let to = required_topic(session, args, "to")?;
    if from == to {
        return Err(CommandError::BadArgs("不能将任务与自身串联".into()));
    }
    let dep_type = text(args, "type").unwrap_or("FS");
    if !VALID_DEP_TYPES.contains(&dep_type) {
        return Err(CommandError::BadArgs(format!(
            "依赖类型仅支持 {}，收到 {dep_type}",
            VALID_DEP_TYPES.join("、")
        )));
    }
    let unlink = flag(args, "unlink").unwrap_or(false);

    if read_task_map(session, from)?.is_none() {
        return Err(CommandError::BadArgs("前置主题还没有任务".into()));
    }
    let mut to_map = read_task_map(session, to)?
        .ok_or_else(|| CommandError::BadArgs("目标主题还没有任务".into()))?;

    let from_id = id_of(session, from);
    let mut deps = match to_map.get("dependencies") {
        None => Vec::new(),
        Some(Value::Array(arr)) => arr.clone(),
        Some(_) => return Err(unknown_shape("dependencies")),
    };

    let prev_deps = deps.clone();
    if unlink {
        deps.retain(|d| d.get("id").and_then(Value::as_str) != Some(from_id.as_str()));
    } else if let Some(existing) = deps
        .iter_mut()
        .find(|d| d.get("id").and_then(Value::as_str) == Some(from_id.as_str()))
    {
        *existing = json!({ "id": from_id, "type": dep_type });
    } else {
        deps.push(json!({ "id": from_id, "type": dep_type }));
    }

    let changed = if deps == prev_deps {
        false
    } else {
        if deps.is_empty() {
            to_map.shift_remove("dependencies");
        } else {
            to_map.insert("dependencies".into(), Value::Array(deps.clone()));
        }
        set_extension(
            session,
            Owner::Topic(to),
            TASK_PROVIDER,
            Some(Value::Object(to_map)),
        )?
    };

    Ok(json!({
        "from": from_id,
        "to": id_of(session, to),
        "type": dep_type,
        "unlink": unlink,
        "changed": changed,
        "dependencies": deps,
    }))
}

/// 9. `gantt.summaryTask`：根据后代子任务汇总开始、截止、时长与平均进度（拒绝已有依赖的任务）。
pub(super) fn summary_task(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut map = read_task_map(session, key)?.unwrap_or_else(|| {
        let mut m = Map::new();
        m.insert("status".into(), Value::String("todo".into()));
        m
    });

    if map
        .get("dependencies")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty())
    {
        return Err(CommandError::BadArgs("汇总任务不能包含依赖关系".into()));
    }

    let doc = session.doc();
    let mut min_start: Option<u64> = None;
    let mut max_due: Option<u64> = None;
    let mut progress_sum = 0.0_f64;
    let mut child_task_count = 0usize;

    for desc in doc.walk(key) {
        if desc == key {
            continue;
        }
        let Ok(Some(child_task)) = read_task_map(session, desc) else {
            continue;
        };
        child_task_count += 1;
        if let Some(s) = child_task.get("start").and_then(Value::as_u64) {
            min_start = Some(min_start.map_or(s, |cur| cur.min(s)));
        }
        if let Some(d) = child_task.get("due").and_then(Value::as_u64) {
            max_due = Some(max_due.map_or(d, |cur| cur.max(d)));
        }
        let p = child_task
            .get("progress")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| {
                if child_task.get("status").and_then(Value::as_str) == Some("done") {
                    1.0
                } else {
                    0.0
                }
            });
        progress_sum += p;
    }

    if child_task_count == 0 {
        return Err(CommandError::BadArgs("该主题下没有可汇总的子任务".into()));
    }

    let (Some(start), Some(due)) = (min_start, max_due) else {
        return Err(CommandError::BadArgs(
            "子任务缺少起止时间，无法计算汇总任务周期".into(),
        ));
    };
    let duration = due.saturating_sub(start);
    let avg_progress = (progress_sum / (child_task_count as f64)).clamp(0.0, 1.0);

    map.insert("start".into(), json!(start));
    map.insert("due".into(), json!(due));
    map.insert("duration".into(), json!(duration));
    map.insert("progress".into(), json!(avg_progress));
    map.insert("summary".into(), Value::Bool(true));

    let next_val = Value::Object(map);
    let changed = set_extension(
        session,
        Owner::Topic(key),
        TASK_PROVIDER,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "childTasks": child_task_count,
        "start": start,
        "due": due,
        "duration": duration,
        "progress": avg_progress,
        "changed": changed,
        "task": next_val,
    }))
}

/// 10. `gantt.exportPdf`：将当前画布的甘特图任务排期导出为 PDF 文件。
pub(super) fn export_pdf(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err(CommandError::BadArgs(
            "导出甘特图 PDF 的路径要以 .pdf 结尾".into(),
        ));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }

    let sheet_idx = sheet(session, args)?;
    let rows = collect_gantt_rows(session, sheet_idx);
    let title = session.doc().sheets()[sheet_idx]
        .title
        .clone()
        .unwrap_or_else(|| "甘特图".to_string());
    // 真实甘特图渲染：与 gantt.exportImage 同一幅时间轴图（任务条+依赖箭头+日期刻度），
    // 栅格化成 JPEG 装进 PDF——不再是纯文字页。
    let tasks = super::tools_ext::collect_gantt_tasks(session, sheet_idx);
    let task_count = tasks.len();
    let (svg, _, _) = mm_export::render_gantt_svg(&title, &tasks);
    let (jpeg, width, height) = mm_export::svg_to_raster(&svg, mm_export::RasterFormat::Jpeg)
        .map_err(CommandError::BadArgs)?;
    let page = PdfImagePage {
        jpeg,
        width,
        height,
    };
    let bytes = pdf_from_jpegs(&[page])
        .ok_or_else(|| CommandError::BadArgs("生成甘特图 PDF 失败".into()))?;
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "sheetIndex": sheet_idx,
        "tasks": task_count.max(rows.len()),
        "pages": 1,
        "bytes": bytes.len(),
    }))
}
