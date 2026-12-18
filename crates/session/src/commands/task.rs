//! 待办与任务引擎命令（`org.xmind.ui.task` 主题扩展）。
//!
//! 依据 `docs/format/02-content-json.md`：
//! - 扩展 provider 为 `org.xmind.ui.task`，位于 `topic.extra["extensions"]` 中；
//! - `content` 支持 `status`（`"todo"` / `"done"`）、`progress`（0.0–1.0）、`priority`（0–9）、
//!   `start` / `due` / `duration`（毫秒时间戳/时长，默认 1 天 = 86_400_000 ms）、
//!   `lockDuration`、`creator`、`assignees`、`dependencies` 等字段；
//! - 既无 `status` 又无 `progress` 的扩展视为无效任务；
//! - 修改任意子字段时必须原样保留 `content` 内的其他已知与未知字段。

use super::fields::{Owner, extension, set_extension, unknown_shape};
use super::{Args, flag, id_of, required_topic};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Map, Number, Value, json};

pub(super) const TASK_PROVIDER: &str = "org.xmind.ui.task";
pub(super) const DEFAULT_DURATION_MS: u64 = 86_400_000;

const STATUS_TODO: &str = "todo";
const STATUS_DONE: &str = "done";
/// UNCONFIRMED：原版 Xmind `content.json` 中“取消待办”的精确 `status` 枚举值尚未经真实样本核实，
/// 本实现暂写入 `"cancelled"` 并在返回结果中通过 `unconfirmed` 明确标注。
const STATUS_CANCELLED_UNCONFIRMED: &str = "cancelled";

fn is_valid_task_content(content: &Map<String, Value>) -> bool {
    let has_status = content
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let has_progress = content
        .get("progress")
        .and_then(Value::as_f64)
        .is_some_and(f64::is_finite);
    has_status || has_progress
}

fn read_task_content(
    session: &Session,
    key: TopicKey,
) -> Result<Option<Map<String, Value>>, CommandError> {
    let Some((_, content)) = extension(session, Owner::Topic(key), TASK_PROVIDER)? else {
        return Ok(None);
    };
    match content {
        Value::Object(map) => Ok(Some(map)),
        _ => Err(unknown_shape(TASK_PROVIDER)),
    }
}

fn require_valid_task_content(
    session: &Session,
    key: TopicKey,
) -> Result<Map<String, Value>, CommandError> {
    let content = read_task_content(session, key)?
        .ok_or_else(|| CommandError::BadArgs("主题上没有待办或任务".into()))?;
    if !is_valid_task_content(&content) {
        return Err(CommandError::BadArgs(
            "任务扩展既缺少 status 也缺少 progress，为免损坏数据不修改它".into(),
        ));
    }
    Ok(content)
}

fn commit_task_content(
    session: &mut Session,
    key: TopicKey,
    prev: Option<&Map<String, Value>>,
    next: Option<Map<String, Value>>,
) -> Result<bool, CommandError> {
    let unchanged = match (prev, next.as_ref()) {
        (None, None) => true,
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    if unchanged {
        return Ok(false);
    }
    set_extension(
        session,
        Owner::Topic(key),
        TASK_PROVIDER,
        next.map(Value::Object),
    )
}

fn parse_progress_pct(args: &Args) -> Result<f64, CommandError> {
    let pct = args
        .get("progress")
        .and_then(Value::as_f64)
        .ok_or_else(|| CommandError::BadArgs("progress 必须是 0 到 100 之间的数字".into()))?;
    if !pct.is_finite() || !(0.0..=100.0).contains(&pct) {
        return Err(CommandError::BadArgs(
            "progress 必须在 0 到 100 之间".into(),
        ));
    }
    Ok(pct)
}

fn parse_priority(args: &Args) -> Result<u64, CommandError> {
    let priority = args
        .get("priority")
        .and_then(Value::as_u64)
        .ok_or_else(|| CommandError::BadArgs("priority 必须是 0 到 9 之间的整数".into()))?;
    if priority > 9 {
        return Err(CommandError::BadArgs(
            "priority 必须是 0 到 9 之间的整数".into(),
        ));
    }
    Ok(priority)
}

fn parse_u64_arg(args: &Args, name: &str) -> Result<Option<u64>, CommandError> {
    let Some(raw) = args.get(name) else {
        return Ok(None);
    };
    let val = raw
        .as_u64()
        .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是非负整数")))?;
    Ok(Some(val))
}

/// 1. `insert.todo`：插入待办事项（保留已有/未知字段）。
pub(super) fn insert_todo(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prev = read_task_content(session, key)?;
    let mut next = prev.clone().unwrap_or_default();
    next.insert("status".into(), Value::String(STATUS_TODO.into()));
    let changed = commit_task_content(session, key, prev.as_ref(), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "status": STATUS_TODO,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 2. `todo.check`：将待办标记为完成（`status: "done"`）。
pub(super) fn todo_check(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    next.insert("status".into(), Value::String(STATUS_DONE.into()));
    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "status": STATUS_DONE,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 3. `todo.uncheck`：将待办标记为未完成（`status: "todo"`）。
pub(super) fn todo_uncheck(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    next.insert("status".into(), Value::String(STATUS_TODO.into()));
    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "status": STATUS_TODO,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 4. `todo.cancel`：将待办标记为取消（标注 `unconfirmed`）。
pub(super) fn todo_cancel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    next.insert(
        "status".into(),
        Value::String(STATUS_CANCELLED_UNCONFIRMED.into()),
    );
    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "status": STATUS_CANCELLED_UNCONFIRMED,
        "unconfirmed": true,
        "unconfirmedNote": "原版 Xmind content.json 中取消待办的 status 字符串尚未核实，暂记为 cancelled",
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 5. `todo.remove`：移除主题上的待办/任务扩展（幂等）。
pub(super) fn todo_remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prev = read_task_content(session, key)?;
    let changed = commit_task_content(session, key, prev.as_ref(), None)?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "removed": prev.is_some(),
        "changed": changed,
    }))
}

/// 6. `insert.task`：插入任务（任务面板：主题关联、开始/截止、优先级、进度、负责人、创建者）。
///
/// 面板语义（docs/format/02 §13.1）：
/// - 默认 `status: "todo"`、`progress: 0.0`；start/due/duration 三者互补算，缺省时长 1 天；
/// - `assignees` 接受字符串或对象数组（对象形态 `{name, role?, status?}` 记录协作邀请状态）；
/// - `creator` 字符串原样写入；`panel: true` 时返回值附带子任务汇总进度 rollupProgress。
pub(super) fn insert_task(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prev = read_task_content(session, key)?;
    let mut next = prev.clone().unwrap_or_default();

    if !next
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        next.insert("status".into(), Value::String(STATUS_TODO.into()));
    }
    if !next
        .get("progress")
        .and_then(Value::as_f64)
        .is_some_and(f64::is_finite)
    {
        next.insert("progress".into(), json!(0.0));
    }

    if args.contains_key("priority") {
        let p = parse_priority(args)?;
        next.insert("priority".into(), Value::Number(Number::from(p)));
    }
    if args.contains_key("progress") {
        let pct = parse_progress_pct(args)?;
        next.insert("progress".into(), json!(pct / 100.0));
    }

    // 日期面板：start/due/duration 互补算（docs/format/02 §13.1「三者可互相补算，缺省时长 1 天」）
    let start_arg = parse_u64_arg(args, "start")?;
    let due_arg = parse_u64_arg(args, "due")?;
    let duration_arg = parse_u64_arg(args, "duration")?;
    if let (Some(s), Some(d)) = (start_arg, due_arg)
        && s > d
    {
        return Err(CommandError::BadArgs(
            "开始时间 start 不能晚于截止时间 due".into(),
        ));
    }
    if let Some(s) = start_arg {
        next.insert("start".into(), Value::Number(Number::from(s)));
    }
    if let Some(d) = due_arg {
        next.insert("due".into(), Value::Number(Number::from(d)));
    }
    if let Some(dur) = duration_arg {
        next.insert("duration".into(), Value::Number(Number::from(dur)));
    }
    // 互补算：有 start/due 补 duration；有 start+duration 补 due；有 due+duration 补 start。
    let cur_start = next.get("start").and_then(Value::as_u64);
    let cur_due = next.get("due").and_then(Value::as_u64);
    let cur_duration = next.get("duration").and_then(Value::as_u64);
    match (cur_start, cur_due, cur_duration) {
        (Some(s), Some(d), None) => {
            next.insert("duration".into(), Value::Number(Number::from(d - s)));
        }
        (Some(s), None, Some(dur)) => {
            next.insert("due".into(), Value::Number(Number::from(s + dur)));
        }
        (None, Some(d), Some(dur)) => {
            next.insert(
                "start".into(),
                Value::Number(Number::from(d.saturating_sub(dur))),
            );
        }
        (Some(_), None, None) if start_arg.is_some() => {
            // 只给开始：缺省时长 1 天补 due 与 duration。
            let s = cur_start.unwrap_or(0);
            next.insert(
                "duration".into(),
                Value::Number(Number::from(DEFAULT_DURATION_MS)),
            );
            next.insert(
                "due".into(),
                Value::Number(Number::from(s + DEFAULT_DURATION_MS)),
            );
        }
        _ => {}
    }
    // 最终一致性校验（含互补算后的结果）。
    if let (Some(s), Some(d)) = (
        next.get("start").and_then(Value::as_u64),
        next.get("due").and_then(Value::as_u64),
    ) && s > d
    {
        return Err(CommandError::BadArgs(
            "开始时间 start 不能晚于截止时间 due".into(),
        ));
    }

    if let Some(creator) = super::text(args, "creator") {
        let trimmed = creator.trim();
        if trimmed.is_empty() {
            return Err(CommandError::BadArgs("creator 不能为空字符串".into()));
        }
        next.insert("creator".into(), Value::String(trimmed.to_string()));
    }

    if let Some(raw) = args.get("assignees") {
        let arr = raw
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("assignees 必须是数组".into()))?;
        let mut list = Vec::with_capacity(arr.len());
        for item in arr {
            list.push(parse_assignee_entry(item)?);
        }
        if list.is_empty() {
            next.shift_remove("assignees");
        } else {
            next.insert("assignees".into(), Value::Array(list));
        }
    }

    let changed = commit_task_content(session, key, prev.as_ref(), Some(next.clone()))?;
    let mut result = json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
        "content": Value::Object(next),
    });
    if flag(args, "panel") == Some(true)
        && let Some(rollup) = rollup_progress(session, key)
    {
        result["rollupProgress"] = json!(rollup);
    }
    Ok(result)
}

/// 解析负责人条目：字符串原样；对象必须有非空 name，role/status 可选且 status 枚举校验。
pub(super) fn parse_assignee_entry(item: &Value) -> Result<Value, CommandError> {
    match item {
        Value::String(s) if !s.trim().is_empty() => Ok(Value::String(s.trim().to_string())),
        Value::String(_) => Err(CommandError::BadArgs("负责人名称不能为空".into())),
        Value::Object(obj) => {
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("负责人对象必须有非空 name".into()))?;
            let mut out = obj.clone();
            out.insert("name".into(), Value::String(name.to_string()));
            if let Some(status) = out.get("status").and_then(Value::as_str) {
                validate_collab_status(status)?;
            }
            Ok(Value::Object(out))
        }
        _ => Err(CommandError::BadArgs(
            "负责人条目必须是非空字符串或含 name 的对象".into(),
        )),
    }
}

/// 协作邀请状态枚举（本软件定义，未经原版确认）：已邀请/已接受/已拒绝/已完成。
pub(super) const COLLAB_STATUSES: &[&str] = &["invited", "accepted", "declined", "completed"];

pub(super) fn validate_collab_status(status: &str) -> Result<(), CommandError> {
    if COLLAB_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(CommandError::BadArgs(format!(
            "协作状态仅支持 {}，收到 {status}",
            COLLAB_STATUSES.join("、")
        )))
    }
}

/// 子任务汇总进度（docs/format/02 §13.1：不带进度的任务由子任务汇总，推断）。
/// 只统计直接子主题中带有效任务且有 progress 的项；没有子任务返回 `None`。
pub(super) fn rollup_progress(session: &Session, key: TopicKey) -> Option<f64> {
    let doc = session.doc();
    let topic = doc.topic(key)?;
    let mut sum = 0.0;
    let mut count = 0usize;
    for &child in topic.children() {
        let Ok(Some(content)) = read_task_content(session, child) else {
            continue;
        };
        if !is_valid_task_content(&content) {
            continue;
        }
        if let Some(p) = content.get("progress").and_then(Value::as_f64) {
            sum += p.clamp(0.0, 1.0);
            count += 1;
        }
    }
    (count > 0).then(|| sum / count as f64)
}

/// 7. `task.remove`：移除主题上的任务扩展（幂等）。
pub(super) fn task_remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    todo_remove(session, args)
}

/// 8. `task.progress`：设置任务进度（入参 `0..=100`，存储 `0.0..=1.0`）。
pub(super) fn task_progress(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let pct = parse_progress_pct(args)?;
    let ratio = pct / 100.0;

    let prev = require_valid_task_content(session, key)?;
    if prev
        .get("progress")
        .and_then(Value::as_f64)
        .is_some_and(|existing| (existing - ratio).abs() < 1e-9)
    {
        return Ok(json!({
            "topic": id_of(session, key),
            "provider": TASK_PROVIDER,
            "progress": ratio,
            "changed": false,
            "content": Value::Object(prev),
        }));
    }

    let mut next = prev.clone();
    next.insert("progress".into(), json!(ratio));
    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "progress": ratio,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 9. `task.priority`：设置任务优先级（整数 `0..=9`）。
pub(super) fn task_priority(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let priority = parse_priority(args)?;

    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    next.insert("priority".into(), Value::Number(Number::from(priority)));
    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "priority": priority,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 10. `task.dates`：设置或清除任务开始日期、截止日期、时长与锁定状态。
pub(super) fn task_dates(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let start_arg = parse_u64_arg(args, "start")?;
    let due_arg = parse_u64_arg(args, "due")?;
    let duration_arg = parse_u64_arg(args, "duration")?;
    let lock_arg = flag(args, "lockDuration");
    let clear_start = flag(args, "clearStart") == Some(true);
    let clear_due = flag(args, "clearDue") == Some(true);
    let clear_duration = flag(args, "clearDuration") == Some(true);

    if start_arg.is_some() && clear_start {
        return Err(CommandError::BadArgs(
            "start 与 clearStart 不能同时指定".into(),
        ));
    }
    if due_arg.is_some() && clear_due {
        return Err(CommandError::BadArgs("due 与 clearDue 不能同时指定".into()));
    }
    if duration_arg.is_some() && clear_duration {
        return Err(CommandError::BadArgs(
            "duration 与 clearDuration 不能同时指定".into(),
        ));
    }

    if start_arg.is_none()
        && due_arg.is_none()
        && duration_arg.is_none()
        && lock_arg.is_none()
        && !clear_start
        && !clear_due
        && !clear_duration
    {
        return Err(CommandError::BadArgs(
            "至少需要指定 start、due、duration、lockDuration 或对应的 clear* 参数之一".into(),
        ));
    }

    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();

    if let Some(ts) = start_arg {
        next.insert("start".into(), Value::Number(Number::from(ts)));
    } else if clear_start {
        next.shift_remove("start");
    }

    if let Some(ts) = due_arg {
        next.insert("due".into(), Value::Number(Number::from(ts)));
    } else if clear_due {
        next.shift_remove("due");
    }

    let effective_start = next.get("start").and_then(Value::as_u64);
    let effective_due = next.get("due").and_then(Value::as_u64);
    if let (Some(s), Some(d)) = (effective_start, effective_due)
        && s > d
    {
        return Err(CommandError::BadArgs(
            "开始时间 start 不能晚于截止时间 due".into(),
        ));
    }

    if let Some(dur) = duration_arg {
        next.insert("duration".into(), Value::Number(Number::from(dur)));
    } else if clear_duration {
        next.shift_remove("duration");
    } else if (start_arg.is_some() || due_arg.is_some()) && !next.contains_key("duration") {
        let computed = match (effective_start, effective_due) {
            (Some(s), Some(d)) => d.saturating_sub(s),
            _ => DEFAULT_DURATION_MS,
        };
        next.insert("duration".into(), Value::Number(Number::from(computed)));
    }

    if let Some(lock) = lock_arg {
        next.insert("lockDuration".into(), Value::Bool(lock));
    }

    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    // 日期变化沿依赖链联动重排（同一事务原子提交，撤销时全部还原）。
    let mut rescheduled = 0usize;
    if changed && let Some(sheet_idx) = session.doc().sheet_of(key) {
        rescheduled = reschedule_sheet(session, sheet_idx)?;
    }
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
        "rescheduled": rescheduled,
        "content": Value::Object(next),
    }))
}

/// 11. `task.duration`：设置任务时长及固定/自动计算模式。
pub(super) fn task_duration(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let duration_arg = parse_u64_arg(args, "duration")?;
    let mode_arg = super::text(args, "mode");
    if duration_arg.is_none() && mode_arg.is_none() {
        return Err(CommandError::BadArgs(
            "duration 和 mode 至少提供一个".into(),
        ));
    }
    if let Some(m) = mode_arg
        && !matches!(m, "fixed" | "auto")
    {
        return Err(CommandError::BadArgs(format!(
            "mode 仅支持 fixed 或 auto，收到 {m}"
        )));
    }

    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    if let Some(dur) = duration_arg {
        next.insert("duration".into(), Value::Number(Number::from(dur)));
    }
    if let Some(mode) = mode_arg {
        let locked = mode == "fixed";
        next.insert("lockDuration".into(), Value::Bool(locked));
        if !locked
            && let (Some(s), Some(d)) = (
                next.get("start").and_then(Value::as_u64),
                next.get("due").and_then(Value::as_u64),
            )
            && d >= s
        {
            next.insert("duration".into(), Value::Number(Number::from(d - s)));
        } else if locked && !next.contains_key("duration") {
            let computed = match (
                next.get("start").and_then(Value::as_u64),
                next.get("due").and_then(Value::as_u64),
            ) {
                (Some(s), Some(d)) if d >= s => d - s,
                _ => DEFAULT_DURATION_MS,
            };
            next.insert("duration".into(), Value::Number(Number::from(computed)));
        }
    }

    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 12. `task.assignee`：设置、添加或移除任务负责人（#236：创建负责人、邀请协作状态记录）。
///
/// 负责人条目支持两种形态：字符串（纯名字）或对象 `{name, role?, status?}`。
/// `role` 记录职责（owner/assignee 等，自由文本）；`status` 记录协作邀请状态
/// （invited/accepted/declined/completed，本软件定义的枚举，未经原版确认）。
/// `setStatus` + `name` 用于邀请状态流转；`add` 可搭配 `role`/`status` 创建对象条目。
pub(super) fn task_assignee(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let list_arg = args.get("assignees");
    let add_arg = super::text(args, "add");
    let remove_arg = super::text(args, "remove");
    let status_arg = super::text(args, "setStatus");
    let name_arg = super::text(args, "name");
    let role_arg = super::text(args, "role");
    let collab_arg = super::text(args, "status");
    if let Some(status) = collab_arg {
        validate_collab_status(status)?;
    }
    if let Some(status) = status_arg {
        validate_collab_status(status)?;
    }
    let ops_count = [
        list_arg.is_some(),
        add_arg.is_some(),
        remove_arg.is_some(),
        status_arg.is_some(),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    if ops_count == 0 {
        return Err(CommandError::BadArgs(
            "assignees、add、remove、setStatus 至少提供一个".into(),
        ));
    }
    if ops_count > 1 {
        return Err(CommandError::BadArgs(
            "assignees、add、remove、setStatus 一次只能用一个".into(),
        ));
    }

    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    // 读出现有列表（字符串与对象形态共存）。
    let mut entries: Vec<Value> = match next.get("assignees") {
        None => Vec::new(),
        Some(Value::Array(arr)) => arr.clone(),
        Some(_) => return Err(unknown_shape("assignees")),
    };
    let entry_name = |v: &Value| -> Option<String> {
        v.as_str()
            .map(str::to_string)
            .or_else(|| v.get("name").and_then(Value::as_str).map(str::to_string))
    };

    if let Some(Value::Array(arr)) = list_arg {
        entries.clear();
        for item in arr {
            let parsed = parse_assignee_entry(item)?;
            let name = entry_name(&parsed).unwrap_or_default();
            if !entries.iter().filter_map(&entry_name).any(|n| n == name) {
                entries.push(parsed);
            }
        }
    } else if list_arg.is_some() {
        return Err(CommandError::BadArgs("assignees 必须是数组".into()));
    }

    if let Some(name) = add_arg {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CommandError::BadArgs("add 不能为空".into()));
        }
        if entries.iter().filter_map(&entry_name).any(|n| n == trimmed) {
            // 已存在同名：有 role/status 时更新对象字段。
            if role_arg.is_some() || collab_arg.is_some() {
                for v in entries.iter_mut() {
                    if entry_name(v).as_deref() == Some(trimmed) {
                        let mut obj = match v {
                            Value::Object(o) => o.clone(),
                            Value::String(s) => {
                                let mut o = Map::new();
                                o.insert("name".into(), Value::String(s.clone()));
                                o
                            }
                            _ => continue,
                        };
                        if let Some(role) = role_arg {
                            obj.insert("role".into(), Value::String(role.to_string()));
                        }
                        if let Some(status) = collab_arg {
                            obj.insert("status".into(), Value::String(status.to_string()));
                        }
                        *v = Value::Object(obj);
                    }
                }
            }
        } else if role_arg.is_some() || collab_arg.is_some() {
            let mut obj = Map::new();
            obj.insert("name".into(), Value::String(trimmed.to_string()));
            if let Some(role) = role_arg {
                obj.insert("role".into(), Value::String(role.to_string()));
            }
            if let Some(status) = collab_arg {
                obj.insert("status".into(), Value::String(status.to_string()));
            }
            entries.push(Value::Object(obj));
        } else {
            entries.push(Value::String(trimmed.to_string()));
        }
    }
    if let Some(name) = remove_arg {
        entries.retain(|v| entry_name(v).as_deref() != Some(name));
    }
    if let Some(status) = status_arg {
        let name = name_arg.ok_or_else(|| {
            CommandError::BadArgs("setStatus 需要同时提供 name 指定负责人".into())
        })?;
        let mut hit = false;
        for v in entries.iter_mut() {
            if entry_name(v).as_deref() == Some(name) {
                hit = true;
                let mut obj = match v {
                    Value::Object(o) => o.clone(),
                    Value::String(s) => {
                        let mut o = Map::new();
                        o.insert("name".into(), Value::String(s.clone()));
                        o
                    }
                    _ => continue,
                };
                obj.insert("status".into(), Value::String(status.to_string()));
                *v = Value::Object(obj);
            }
        }
        if !hit {
            return Err(CommandError::BadArgs(format!("负责人列表里没有 {name}")));
        }
    }

    if entries.is_empty() {
        next.shift_remove("assignees");
    } else {
        next.insert("assignees".into(), Value::Array(entries));
    }

    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

const DEP_TYPES: &[&str] = &["FS", "SS", "FF", "SF"];

/// 依赖图：从整张画布扫描出的 `后续 → [(前置 key, type)]` 邻接表。
type DepGraph = std::collections::BTreeMap<TopicKey, Vec<(TopicKey, String)>>;

/// 扫描画布上全部任务依赖（显式栈遍历）。
fn scan_dependencies(session: &Session, sheet_idx: usize) -> DepGraph {
    let mut graph = DepGraph::new();
    let Some(sheet) = session.doc().sheets().get(sheet_idx) else {
        return graph;
    };
    for key in session.doc().walk(sheet.root) {
        let Ok(Some(content)) = read_task_content(session, key) else {
            continue;
        };
        let Some(arr) = content.get("dependencies").and_then(Value::as_array) else {
            continue;
        };
        let mut preds = Vec::new();
        for dep in arr {
            let Some(id) = dep.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Some(pred_key) = session.doc().find(id) {
                let ty = dep
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("FS")
                    .to_string();
                preds.push((pred_key, ty));
            }
        }
        if !preds.is_empty() {
            graph.insert(key, preds);
        }
    }
    graph
}

/// 迭代式循环检测（显式栈）：在「现有图 + 候选边 succ→pred」里检查从 pred
/// 出发能否沿依赖方向回到 succ。能回到则新边构成环。
/// 方向：succ 依赖 pred，沿边 succ→pred 走；若 pred 的传递前置里包含 succ，则成环。
fn would_cycle(session: &Session, sheet_idx: usize, succ: TopicKey, pred: TopicKey) -> bool {
    let mut graph = scan_dependencies(session, sheet_idx);
    graph.entry(succ).or_default().push((pred, "FS".into()));
    // 从 pred 沿「依赖方向」（节点 → 它的前置）走，看能否到达 succ。
    let mut visited = std::collections::BTreeSet::new();
    let mut stack = vec![pred];
    while let Some(node) = stack.pop() {
        if node == succ {
            return true;
        }
        if !visited.insert(node) {
            continue;
        }
        if let Some(preds) = graph.get(&node) {
            for (p, _) in preds {
                stack.push(*p);
            }
        }
    }
    false
}

/// 依赖的双向索引：前置（本任务依赖谁）与后继（谁依赖本任务）。
fn dependency_indexes(session: &Session, key: TopicKey) -> (Vec<String>, Vec<String>) {
    let sheet_idx = session.doc().sheet_of(key).unwrap_or(0);
    let graph = scan_dependencies(session, sheet_idx);
    let predecessors: Vec<String> = graph
        .get(&key)
        .map(|preds| preds.iter().map(|(k, _)| id_of(session, *k)).collect())
        .unwrap_or_default();
    let mut successors: Vec<String> = graph
        .iter()
        .filter(|(k, preds)| **k != key && preds.iter().any(|(p, _)| *p == key))
        .map(|(k, _)| id_of(session, *k))
        .collect();
    successors.sort();
    (predecessors, successors)
}

/// 任务日期快照。
#[derive(Clone, Copy)]
struct Dates {
    start: Option<u64>,
    due: Option<u64>,
    duration: Option<u64>,
}

fn dates_of(content: &serde_json::Map<String, Value>) -> Dates {
    Dates {
        start: content.get("start").and_then(Value::as_u64),
        due: content.get("due").and_then(Value::as_u64),
        duration: content.get("duration").and_then(Value::as_u64),
    }
}

/// 画布的任务排期上下文：是否跳过非工作日 + 工作日历。
fn schedule_context(session: &Session, sheet_idx: usize) -> (bool, super::task_calc::Calendar) {
    let mut skip = false;
    let mut cal = super::task_calc::Calendar::default();
    let Some(sheet) = session.doc().sheets().get(sheet_idx) else {
        return (skip, cal);
    };
    // 原版字段 nonWorkingDaysSkipping: "skip"
    if sheet
        .extra
        .get("nonWorkingDaysSkipping")
        .and_then(Value::as_str)
        == Some("skip")
    {
        skip = true;
    }
    let mut legacy_skip = false;
    if let Some(exts) = sheet.extra.get("extensions").and_then(Value::as_array) {
        for ext in exts {
            let provider = ext.get("provider").and_then(Value::as_str);
            let Some(content) = ext.get("content") else {
                continue;
            };
            match provider {
                Some("org.xmind.ui.task.settings") => {
                    if content.get("skipNonWorkingDays").and_then(Value::as_bool) == Some(true) {
                        legacy_skip = true;
                    }
                }
                Some("org.xmind.ui.working-day-settings") | Some("org.xmind.ui.task.calendar") => {
                    cal = super::task_calc::Calendar::from_json(content);
                    if cal.working_days.is_empty() {
                        // 未配置周工作日时使用原版常见默认：周一到周五。
                        cal.working_days = vec![1, 2, 3, 4, 5];
                    }
                }
                _ => {}
            }
        }
    }
    skip = skip || legacy_skip;
    if cal.working_days.is_empty() {
        cal.working_days = vec![1, 2, 3, 4, 5];
    }
    (skip, cal)
}

/// 沿依赖关系重排整张画布的任务日期（#237 排期变化、#239 跳过非工作日真实生效）。
///
/// 规则：拓扑序处理；FS/SS 约束开始时间，FF/SF 约束截止时间；保持时长不变平移。
/// 带环的存量数据（检测引入前写入）跳过排期，不报错。全部修改在当前事务内落成 Op。
/// 返回被重排的任务数。
fn reschedule_sheet(session: &mut Session, sheet_idx: usize) -> Result<usize, CommandError> {
    use super::task_calc::{DAY_MS, align_or};
    let graph = scan_dependencies(session, sheet_idx);
    if graph.is_empty() {
        return Ok(0);
    }
    let (skip, cal) = schedule_context(session, sheet_idx);

    // Kahn 拓扑排序（迭代）：入度 = 前置数量。有环时放弃排期。
    let mut indegree: std::collections::BTreeMap<TopicKey, usize> =
        std::collections::BTreeMap::new();
    let mut nodes: Vec<TopicKey> = Vec::new();
    for (succ, preds) in &graph {
        if !nodes.contains(succ) {
            nodes.push(*succ);
        }
        for (p, _) in preds {
            if !nodes.contains(p) {
                nodes.push(*p);
            }
        }
    }
    for node in &nodes {
        indegree.insert(*node, graph.get(node).map_or(0, Vec::len));
    }
    let mut queue: std::collections::VecDeque<TopicKey> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(k, _)| *k)
        .collect();
    let mut order: Vec<TopicKey> = Vec::new();
    while let Some(node) = queue.pop_front() {
        order.push(node);
        for (succ, preds) in &graph {
            if preds.iter().any(|(p, _)| *p == node)
                && let Some(d) = indegree.get_mut(succ)
            {
                *d = d.saturating_sub(1);
                if *d == 0 {
                    queue.push_back(*succ);
                }
            }
        }
    }
    if order.len() < indegree.len() {
        // 存量环数据：拒绝写入时检测不到（历史上写入的环），排期跳过但不报错。
        return Ok(0);
    }

    // 按拓扑序推算。先收集每个任务的当前日期快照（只读）。
    let mut dates: std::collections::BTreeMap<TopicKey, Dates> = std::collections::BTreeMap::new();
    for key in &nodes {
        if let Ok(Some(content)) = read_task_content(session, *key) {
            dates.insert(*key, dates_of(&content));
        }
    }

    let mut updates: Vec<(TopicKey, u64, u64)> = Vec::new();
    for node in &order {
        let Some(preds) = graph.get(node) else {
            continue;
        };
        let Some(me) = dates.get(node).copied() else {
            continue;
        };
        let (Some(mut start), Some(mut due)) = (me.start, me.due) else {
            continue; // 日期不全的任务不参与排期
        };
        let duration = me
            .duration
            .unwrap_or_else(|| due.saturating_sub(start).max(DAY_MS));
        for (pred_key, ty) in preds {
            let Some(pd) = dates.get(pred_key).copied() else {
                continue;
            };
            let (Some(p_start), Some(p_due)) = (pd.start, pd.due) else {
                continue;
            };
            match ty.as_str() {
                "SS" => {
                    let min_start = align_or(&cal, p_start, skip);
                    if start < min_start {
                        start = min_start;
                        due = cal
                            .due_after(start, duration, skip)
                            .unwrap_or(start + duration);
                    }
                }
                "FF" => {
                    if due < p_due {
                        due = align_or(&cal, p_due, skip);
                        start = cal
                            .start_before(due, duration, skip)
                            .unwrap_or(due.saturating_sub(duration));
                    }
                }
                "SF" => {
                    if due < p_start {
                        due = align_or(&cal, p_start, skip);
                        start = cal
                            .start_before(due, duration, skip)
                            .unwrap_or(due.saturating_sub(duration));
                    }
                }
                _ => {
                    // FS（默认）：后续开始 ≥ 前置截止 +1ms
                    let min_start = align_or(&cal, p_due.saturating_add(1), skip);
                    if start < min_start {
                        start = min_start;
                        due = cal
                            .due_after(start, duration, skip)
                            .unwrap_or(start + duration);
                    }
                }
            }
        }
        // 跳过非工作日时，最终落点也对齐工作日
        if skip
            && let Some(aligned) = cal.align_working_ms(start)
            && aligned != start
        {
            let shift = aligned - start;
            start = aligned;
            due = due.saturating_add(shift);
        }
        if start != me.start.unwrap_or(0) || due != me.due.unwrap_or(0) {
            if let Some(d) = dates.get_mut(node) {
                d.start = Some(start);
                d.due = Some(due);
            }
            updates.push((*node, start, due));
        }
    }

    // 落成 Op（同一事务内，原子可撤销）。
    let mut count = 0usize;
    for (key, start, due) in updates {
        let prev = require_valid_task_content(session, key)?;
        let mut next = prev.clone();
        next.insert("start".into(), Value::Number(Number::from(start)));
        next.insert("due".into(), Value::Number(Number::from(due)));
        if commit_task_content(session, key, Some(&prev), Some(next))? {
            count += 1;
        }
    }
    Ok(count)
}

/// 13. `task.dependency`：添加或移除任务依赖关系（#237：四种类型 + 双向索引 + 循环拒绝 + 排期联动）。
pub(super) fn task_dependency(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let target_key = required_topic(session, args, "target")?;
    if key == target_key {
        return Err(CommandError::BadArgs("任务不能依赖自身".into()));
    }
    let target_id = id_of(session, target_key);
    let remove = flag(args, "remove") == Some(true);
    let dep_type = super::text(args, "type").unwrap_or("FS");
    if !DEP_TYPES.contains(&dep_type) {
        return Err(CommandError::BadArgs(format!(
            "依赖类型仅支持 {}，收到 {dep_type}",
            DEP_TYPES.join("、")
        )));
    }

    // 循环依赖检测（显式栈迭代）：只对同画布任务生效。
    if !remove {
        let same_sheet = session.doc().sheet_of(key) == session.doc().sheet_of(target_key);
        if same_sheet
            && let Some(sheet_idx) = session.doc().sheet_of(key)
            && would_cycle(session, sheet_idx, key, target_key)
        {
            return Err(CommandError::BadArgs(
                "这条依赖会形成循环依赖，已拒绝；请先解除其中一环".into(),
            ));
        }
    }

    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    let mut deps: Vec<Value> = match next.get("dependencies") {
        None => Vec::new(),
        Some(Value::Array(arr)) => arr.clone(),
        Some(_) => return Err(unknown_shape("dependencies")),
    };

    if remove {
        deps.retain(|item| item.get("id").and_then(Value::as_str) != Some(target_id.as_str()));
    } else if let Some(existing) = deps
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(target_id.as_str()))
    {
        if let Some(obj) = existing.as_object_mut() {
            obj.insert("type".into(), Value::String(dep_type.into()));
        }
    } else {
        deps.push(json!({ "type": dep_type, "id": target_id }));
    }

    if deps.is_empty() {
        next.shift_remove("dependencies");
    } else {
        next.insert("dependencies".into(), Value::Array(deps));
    }

    let changed = commit_task_content(session, key, Some(&prev), Some(next.clone()))?;

    // 排期联动：依赖变化后沿拓扑序重排受影响任务（同一事务原子提交）。
    let mut rescheduled = 0usize;
    if let Some(sheet_idx) = session.doc().sheet_of(key) {
        rescheduled = reschedule_sheet(session, sheet_idx)?;
    }

    let (predecessors, successors) = dependency_indexes(session, key);
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
        "predecessors": predecessors,
        "successors": successors,
        "rescheduled": rescheduled,
        "content": Value::Object(next),
    }))
}

/// 14. `task.highlight`：按完成状态筛选并突出画布上的任务/待办主题。
pub(super) fn task_highlight(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = super::sheet(session, args)?;
    let filter = super::text(args, "filter").unwrap_or("done");
    if !matches!(filter, "done" | "todo" | "all") {
        return Err(CommandError::BadArgs(format!(
            "filter 仅支持 done、todo 或 all，收到 {filter}"
        )));
    }
    let root = session.doc().sheets()[sheet_idx].root;
    let mut matched = Vec::new();
    for key in session.doc().walk(root) {
        let Ok(Some(content)) = read_task_content(session, key) else {
            continue;
        };
        if !is_valid_task_content(&content) {
            continue;
        }
        let status = content.get("status").and_then(Value::as_str);
        let cancelled = status == Some(STATUS_CANCELLED_UNCONFIRMED);
        let is_done = !cancelled
            && (status == Some(STATUS_DONE)
                || content
                    .get("progress")
                    .and_then(Value::as_f64)
                    .is_some_and(|p| p >= 1.0));
        // 取消是独立于完成/未完成的第三态：done 与 todo 过滤器都不命中它。
        let include = match filter {
            "done" => is_done,
            "todo" => !is_done && !cancelled,
            _ => true,
        };
        if include {
            matched.push(id_of(session, key));
        }
    }
    Ok(json!({
        "sheetIndex": sheet_idx,
        "filter": filter,
        "topics": matched,
    }))
}
