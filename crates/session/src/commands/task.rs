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

/// 6. `insert.task`：插入任务（默认 `status: "todo"`、`progress: 0.0`，保留已有/未知字段）。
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

    let changed = commit_task_content(session, key, prev.as_ref(), Some(next.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
        "content": Value::Object(next),
    }))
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
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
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

/// 12. `task.assignee`：设置、添加或移除任务负责人列表。
pub(super) fn task_assignee(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let list_arg = args.get("assignees");
    let add_arg = super::text(args, "add");
    let remove_arg = super::text(args, "remove");
    if list_arg.is_none() && add_arg.is_none() && remove_arg.is_none() {
        return Err(CommandError::BadArgs(
            "assignees、add、remove 至少提供一个".into(),
        ));
    }
    if list_arg.is_some() && (add_arg.is_some() || remove_arg.is_some()) {
        return Err(CommandError::BadArgs(
            "assignees 不能与 add 或 remove 同时使用".into(),
        ));
    }

    let prev = require_valid_task_content(session, key)?;
    let mut next = prev.clone();
    let mut assignees: Vec<String> = match list_arg {
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        CommandError::BadArgs("assignees 中的每一项必须是非空字符串".into())
                    })?;
                if !out.iter().any(|x| x == s) {
                    out.push(s.to_string());
                }
            }
            out
        }
        Some(_) => {
            return Err(CommandError::BadArgs("assignees 必须是字符串数组".into()));
        }
        None => match next.get("assignees") {
            None => Vec::new(),
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            Some(_) => return Err(unknown_shape("assignees")),
        },
    };

    if let Some(name) = add_arg {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CommandError::BadArgs("add 不能为空".into()));
        }
        if !assignees.iter().any(|x| x == trimmed) {
            assignees.push(trimmed.to_string());
        }
    }
    if let Some(name) = remove_arg {
        assignees.retain(|x| x != name);
    }

    if assignees.is_empty() {
        next.shift_remove("assignees");
    } else {
        next.insert(
            "assignees".into(),
            Value::Array(assignees.into_iter().map(Value::String).collect()),
        );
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

/// 13. `task.dependency`：添加或移除任务依赖关系（`[{type, id}]`）。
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
    Ok(json!({
        "topic": id_of(session, key),
        "provider": TASK_PROVIDER,
        "changed": changed,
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
        let is_done = content.get("status").and_then(Value::as_str) == Some(STATUS_DONE)
            || content
                .get("progress")
                .and_then(Value::as_f64)
                .is_some_and(|p| p >= 1.0);
        let include = match filter {
            "done" => is_done,
            "todo" => !is_done,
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
