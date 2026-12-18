//! 高级偏好设置、日历管理与自定义快捷键命令（Module 10）：
//! `pref.quickEntryAtLogin`、`pref.autoUpdate`、`pref.usageStats`、`pref.lastTheme`、
//! `pref.cjkFont`、`pref.shareItems`、`pref.calendars`、`pref.shortcuts`、
//! `pref.watermark`、`pref.themeChangeAction`

use super::{Args, flag, text};
use crate::{CommandError, Session};
use serde_json::{Map, Value, json};

const CALENDARS_KEY: &str = "projectCalendars";
const SHORTCUTS_KEY: &str = "customShortcuts";
const SHARE_ITEMS_KEY: &str = "shareItems";

fn toggle_bool_pref(
    session: &mut Session,
    args: &Args,
    key: &str,
    default_val: bool,
) -> Result<Value, CommandError> {
    let cur = session
        .preference(key)
        .and_then(Value::as_bool)
        .unwrap_or(default_val);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    session.set_preference(key, json!(enabled))?;
    Ok(json!({ "enabled": enabled }))
}

/// 1. `pref.quickEntryAtLogin`：进入系统后启动快捷输入。
pub(super) fn pref_quick_entry_at_login(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    toggle_bool_pref(session, args, "quickEntryAtLogin", false)
}

/// 2. `pref.autoUpdate`：自动安装更新。
pub(super) fn pref_auto_update(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_bool_pref(session, args, "autoUpdate", true)
}

/// 3. `pref.usageStats`：自动发送使用统计。
pub(super) fn pref_usage_stats(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_bool_pref(session, args, "usageStats", false)
}

/// 4. `pref.lastTheme`：新建空白导图使用上次的骨架和配色。
pub(super) fn pref_last_theme(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_bool_pref(session, args, "lastTheme", false)
}

/// 5. `pref.cjkFont`：默认中日韩字体（空串或省略恢复系统默认）。
pub(super) fn pref_cjk_font(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let font = text(args, "font").map(str::trim).filter(|s| !s.is_empty());
    let val = match font {
        Some(f) => json!(f),
        None => Value::Null,
    };
    session.set_preference("cjkFont", val.clone())?;
    Ok(json!({ "font": val }))
}

/// 6. `pref.shareItems`：配置分享菜单项显示/隐藏与印象笔记连接状态。
pub(super) fn pref_share_items(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = session
        .preference(SHARE_ITEMS_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert(
                "items".into(),
                json!(["copyLink", "exportImage", "email", "evernote"]),
            );
            m.insert("evernoteConnected".into(), json!(false));
            m
        });

    if let Some(items_val) = args.get("items") {
        let arr = items_val
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("items 必须是字符串数组".into()))?;
        let mut clean = Vec::with_capacity(arr.len());
        for v in arr {
            let s = v
                .as_str()
                .ok_or_else(|| CommandError::BadArgs("items 元素必须是字符串".into()))?
                .trim();
            if !s.is_empty() && !clean.iter().any(|x| x == s) {
                clean.push(s.to_string());
            }
        }
        cfg.insert("items".into(), json!(clean));
    }

    if let Some(toggle_name) = text(args, "toggle") {
        let mut list: Vec<String> = cfg
            .get("items")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if let Some(pos) = list.iter().position(|x| x == toggle_name) {
            list.remove(pos);
        } else {
            list.push(toggle_name.to_string());
        }
        cfg.insert("items".into(), json!(list));
    }

    if let Some(ev) = flag(args, "evernoteConnected") {
        cfg.insert("evernoteConnected".into(), json!(ev));
    }

    let out = Value::Object(cfg);
    session.set_preference(SHARE_ITEMS_KEY, out.clone())?;
    Ok(out)
}

fn load_calendars(session: &Session) -> Vec<Value> {
    session
        .preference(CALENDARS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            vec![json!({
                "id": "default",
                "name": "标准工作日历",
                "workingDays": [1, 2, 3, 4, 5],
                "exceptions": [],
            })]
        })
}

/// 7. `pref.calendars`：项目日历管理（list/create/duplicate/rename/delete/setWorkingDays/setExceptions）。
pub(super) fn pref_calendars(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut cals = load_calendars(session);

    match action {
        "list" => Ok(json!({ "count": cals.len(), "calendars": cals })),
        "create" => {
            let name = text(args, "name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("create 需要非空 name".into()))?;
            let id = format!("cal-{}", session.fresh_id());
            let entry = json!({
                "id": id,
                "name": name,
                "workingDays": args.get("workingDays").cloned().unwrap_or_else(|| json!([1, 2, 3, 4, 5])),
                "exceptions": args.get("exceptions").cloned().unwrap_or_else(|| json!([])),
            });
            cals.push(entry.clone());
            session.set_preference(CALENDARS_KEY, Value::Array(cals.clone()))?;
            Ok(json!({ "action": "create", "calendar": entry, "count": cals.len() }))
        }
        "duplicate" => {
            let target_id = text(args, "id")
                .ok_or_else(|| CommandError::BadArgs("duplicate 需要 id".into()))?;
            let mut copy = cals
                .iter()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(target_id))
                .cloned()
                .ok_or_else(|| CommandError::BadArgs(format!("找不到日历 {target_id}")))?;
            let new_id = format!("cal-{}", session.fresh_id());
            if let Some(obj) = copy.as_object_mut() {
                let orig_name = obj.get("name").and_then(Value::as_str).unwrap_or("日历");
                let new_name = text(args, "name")
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{orig_name} 副本"));
                obj.insert("id".into(), json!(new_id));
                obj.insert("name".into(), json!(new_name));
            }
            cals.push(copy.clone());
            session.set_preference(CALENDARS_KEY, Value::Array(cals.clone()))?;
            Ok(json!({ "action": "duplicate", "calendar": copy, "count": cals.len() }))
        }
        "rename" => {
            let target_id =
                text(args, "id").ok_or_else(|| CommandError::BadArgs("rename 需要 id".into()))?;
            let new_name = text(args, "name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("rename 需要非空 name".into()))?;
            let item = cals
                .iter_mut()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(target_id))
                .ok_or_else(|| CommandError::BadArgs(format!("找不到日历 {target_id}")))?;
            if let Some(obj) = item.as_object_mut() {
                obj.insert("name".into(), json!(new_name));
            }
            let updated = item.clone();
            session.set_preference(CALENDARS_KEY, Value::Array(cals.clone()))?;
            Ok(json!({ "action": "rename", "calendar": updated }))
        }
        "delete" => {
            let target_id =
                text(args, "id").ok_or_else(|| CommandError::BadArgs("delete 需要 id".into()))?;
            if cals.len() <= 1 {
                return Err(CommandError::BadArgs("至少保留一个项目日历".into()));
            }
            let before = cals.len();
            cals.retain(|c| c.get("id").and_then(Value::as_str) != Some(target_id));
            if cals.len() == before {
                return Err(CommandError::BadArgs(format!("找不到日历 {target_id}")));
            }
            session.set_preference(CALENDARS_KEY, Value::Array(cals.clone()))?;
            Ok(json!({ "action": "delete", "deleted": target_id, "count": cals.len() }))
        }
        "setWorkingDays" => {
            let target_id = text(args, "id").unwrap_or("default");
            let days = args
                .get("workingDays")
                .and_then(Value::as_array)
                .ok_or_else(|| CommandError::BadArgs("workingDays 必须是 0–6 整数数组".into()))?;
            for d in days {
                if d.as_u64().is_none_or(|n| n > 6) {
                    return Err(CommandError::BadArgs("工作日序号必须在 0–6 之间".into()));
                }
            }
            let item = cals
                .iter_mut()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(target_id))
                .ok_or_else(|| CommandError::BadArgs(format!("找不到日历 {target_id}")))?;
            if let Some(obj) = item.as_object_mut() {
                obj.insert("workingDays".into(), Value::Array(days.clone()));
            }
            let updated = item.clone();
            session.set_preference(CALENDARS_KEY, Value::Array(cals))?;
            Ok(json!({ "action": "setWorkingDays", "calendar": updated }))
        }
        "setExceptions" => {
            let target_id = text(args, "id").unwrap_or("default");
            let exc = args
                .get("exceptions")
                .and_then(Value::as_array)
                .ok_or_else(|| CommandError::BadArgs("exceptions 必须是数组".into()))?;
            let item = cals
                .iter_mut()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(target_id))
                .ok_or_else(|| CommandError::BadArgs(format!("找不到日历 {target_id}")))?;
            if let Some(obj) = item.as_object_mut() {
                obj.insert("exceptions".into(), Value::Array(exc.clone()));
            }
            let updated = item.clone();
            session.set_preference(CALENDARS_KEY, Value::Array(cals))?;
            Ok(json!({ "action": "setExceptions", "calendar": updated }))
        }
        other => Err(CommandError::BadArgs(format!(
            "未知日历动作 {other}，可用：list/create/duplicate/rename/delete/setWorkingDays/setExceptions"
        ))),
    }
}

/// 8. `pref.shortcuts`：自定义快捷键管理（list/search/set/reset/resetAll，含冲突检测）。
pub(super) fn pref_shortcuts(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut custom = session
        .preference(SHORTCUTS_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" | "search" => {
            let q = text(args, "query").unwrap_or("").trim().to_lowercase();
            let mut entries = Vec::new();
            for item in mm_catalog::items() {
                let effective = custom
                    .get(item.id)
                    .and_then(Value::as_str)
                    .unwrap_or(item.shortcut);
                if effective.is_empty() && !custom.contains_key(item.id) {
                    continue;
                }
                if !q.is_empty() {
                    let hay = format!("{} {} {}", item.id, item.title, effective).to_lowercase();
                    if !hay.contains(&q) {
                        continue;
                    }
                }
                entries.push(json!({
                    "command": item.id,
                    "title": item.title,
                    "shortcut": effective,
                    "customized": custom.contains_key(item.id),
                }));
            }
            Ok(json!({
                "action": action,
                "count": entries.len(),
                "items": entries,
            }))
        }
        "set" => {
            let cmd = text(args, "command")
                .ok_or_else(|| CommandError::BadArgs("set 需要 command 参数".into()))?;
            if !mm_catalog::items().iter().any(|item| item.id == cmd) {
                return Err(CommandError::BadArgs(format!(
                    "未登记的命令 {cmd}：键位录入只对功能清单中的命令开放"
                )));
            }
            let keys = text(args, "shortcut")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("set 需要非空 shortcut 参数".into()))?;
            validate_shortcut_text(keys)?;

            let mut conflicts = Vec::new();
            let probe = canonical_shortcut(keys);
            for item in mm_catalog::items() {
                if item.id == cmd {
                    continue;
                }
                let effective = custom
                    .get(item.id)
                    .and_then(Value::as_str)
                    .unwrap_or(item.shortcut);
                // 规范化后比较：符号形态（⇧⌘Z）与文字形态（Cmd+Shift+Z）视为同一键位。
                let same = effective == keys
                    || probe
                        .as_deref()
                        .zip(canonical_shortcut(effective).as_deref())
                        .is_some_and(|(a, b)| a == b);
                if same {
                    conflicts.push(item.id.to_string());
                }
            }

            custom.insert(cmd.to_string(), json!(keys));
            session.set_preference(SHORTCUTS_KEY, Value::Object(custom))?;
            Ok(json!({
                "action": "set",
                "command": cmd,
                "shortcut": keys,
                "conflicts": conflicts,
            }))
        }
        "reset" => {
            let cmd = text(args, "command")
                .ok_or_else(|| CommandError::BadArgs("reset 需要 command 参数".into()))?;
            let removed = custom.remove(cmd).is_some();
            session.set_preference(SHORTCUTS_KEY, Value::Object(custom))?;
            Ok(json!({
                "action": "reset",
                "command": cmd,
                "reset": removed,
            }))
        }
        "resetAll" => {
            let cleared = custom.len();
            session.set_preference(SHORTCUTS_KEY, Value::Object(Map::new()))?;
            Ok(json!({
                "action": "resetAll",
                "cleared": cleared,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "未知快捷键动作 {other}，可用：list/search/set/reset/resetAll"
        ))),
    }
}

/// 把键位文本规范化为可比较的 canonical 形态：
/// `ctrl+alt+cmd+shift+<键名小写>`。符号与文字修饰键等价（⌘=cmd、⌃=ctrl、⌥=alt、⇧=shift），
/// 顺序无关；键名统一小写。解析失败返回 None。
fn canonical_shortcut(keys: &str) -> Option<String> {
    // 先整体 ASCII 小写化：修饰词全是 ASCII，按字节长度剥离不会切到多字节字符内部；
    // 键名里的多字节字符（如 ⌫）保持原样，反正会在合法性检查中被判为无效。
    let lowered = keys.to_ascii_lowercase();
    let mut rest: &str = &lowered;
    // 修饰键位掩码：bit0=cmd bit1=ctrl bit2=alt bit3=shift
    let mut mask = 0u8;
    let symbols: [(&str, u8); 4] = [("⌘", 1), ("⌃", 2), ("⌥", 4), ("⇧", 8)];
    let words: [(&str, u8); 7] = [
        ("cmd+", 1),
        ("command+", 1),
        ("ctrl+", 2),
        ("control+", 2),
        ("alt+", 4),
        ("option+", 4),
        ("shift+", 8),
    ];
    loop {
        let mut advanced = false;
        for (sym, bit) in symbols {
            if let Some(tail) = rest.strip_prefix(sym) {
                mask |= bit;
                rest = tail;
                advanced = true;
            }
        }
        for (word, bit) in words {
            if let Some(tail) = rest.strip_prefix(word) {
                mask |= bit;
                rest = tail;
                advanced = true;
            }
        }
        if !advanced {
            break;
        }
    }
    let (cmd, ctrl, alt, shift) = (mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0);
    let key_name = rest.trim().to_ascii_lowercase();
    if key_name.is_empty() {
        return None;
    }
    let valid = if key_name.chars().count() == 1 {
        key_name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c.is_ascii_punctuation())
    } else if let Some(num) = key_name.strip_prefix('f') {
        num.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n))
    } else {
        matches!(
            key_name.as_str(),
            "tab"
                | "enter"
                | "return"
                | "space"
                | "escape"
                | "esc"
                | "delete"
                | "backspace"
                | "up"
                | "down"
                | "left"
                | "right"
                | "arrowup"
                | "arrowdown"
                | "arrowleft"
                | "arrowright"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
                | "insert"
        )
    };
    if !valid {
        return None;
    }
    let key_name = if key_name == "return" {
        "enter"
    } else {
        key_name.as_str()
    };
    let key_name = if key_name == "esc" {
        "escape"
    } else {
        key_name
    };
    Some(format!(
        "{}{}{}{}{}",
        if ctrl { "ctrl+" } else { "" },
        if alt { "alt+" } else { "" },
        if cmd { "cmd+" } else { "" },
        if shift { "shift+" } else { "" },
        key_name
    ))
}

/// 键位录入校验：与桌面按键分派 hook（drag_shortcut_hooks）同一语法族——
/// 修饰键 Cmd/Ctrl/Alt/Shift 或符号 ⌘⌃⌥⇧（可叠加），键名为单字符、F1–F24 或
/// 命名键（Tab/Enter/Space/Escape/Delete/Backspace/方向键/Home/End/PageUp/PageDown/Insert）。
/// 解析不出完整键位的录入直接拒绝：存进去也无法分派，只会误导用户。
fn validate_shortcut_text(keys: &str) -> Result<(), CommandError> {
    if canonical_shortcut(keys).is_none() {
        return Err(CommandError::BadArgs(format!(
            "无法解析键位 {keys}：修饰键用 Cmd/Ctrl/Alt/Shift 或 ⌘⌃⌥⇧，键名为单字符、F1–F24 或命名键"
        )));
    }
    Ok(())
}

/// 9. `pref.watermark`：在文件中显示水印开关。
pub(super) fn pref_watermark(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_bool_pref(session, args, "showWatermark", false)
}

/// 10. `pref.themeChangeAction`：修改风格时的处理方式（overwrite/keepCustom/ask）。
pub(super) fn pref_theme_change_action(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let action = text(args, "action").ok_or_else(|| {
        CommandError::BadArgs("缺少 action 参数（overwrite/keepCustom/ask）".into())
    })?;
    if !matches!(action, "overwrite" | "keepCustom" | "ask") {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 overwrite、keepCustom 或 ask，收到 {action}"
        )));
    }
    session.set_preference("themeChangeAction", json!(action))?;
    Ok(json!({ "action": action }))
}

#[cfg(test)]
mod canonical_tests {
    use super::canonical_shortcut;

    #[test]
    fn canonical_normalizes_symbol_and_text_modifiers() {
        assert_eq!(canonical_shortcut("⇧⌘Z").as_deref(), Some("cmd+shift+z"));
        assert_eq!(
            canonical_shortcut("Cmd+Shift+Z").as_deref(),
            Some("cmd+shift+z")
        );
        assert_eq!(canonical_shortcut("⌘Z").as_deref(), Some("cmd+z"));
    }
}
