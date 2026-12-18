//! 窗口管理、快捷输入窗口入口与通用偏好设置命令（Module 9）：
//! `window.tile`、`window.mergeAll`、`window.switch`、`window.tabMenu`、
//! `app.openQuickEntry`、`pref.toolbarEffect`、`pref.language`、`pref.weekStart`、
//! `pref.autoOpenAgent`、`pref.spellCheck`

use super::{Args, flag, index, text};
use crate::{CommandError, Session};
use serde_json::{Value, json};

const TILE_MODES: &[&str] = &[
    "fill",
    "center",
    "left",
    "right",
    "top",
    "bottom",
    "topLeft",
    "topRight",
    "bottomLeft",
    "bottomRight",
    "fullScreenLeft",
    "fullScreenRight",
    "reset",
];

const LANGUAGES: &[&str] = &[
    "auto", "zh-CN", "zh-TW", "en", "ja", "ko", "de", "fr", "es", "pt", "ru", "it", "nl", "th",
    "vi", "id",
];

const WEEK_STARTS: &[&str] = &[
    "system",
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// 1. `window.tile`：设置系统窗口平铺/居中/填充布局模式。
pub(super) fn window_tile(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mode = text(args, "mode").unwrap_or("fill");
    if !TILE_MODES.contains(&mode) {
        return Err(CommandError::BadArgs(format!(
            "未知的窗口平铺模式 {mode}，可用：{}",
            TILE_MODES.join("、")
        )));
    }
    session.set_preference("windowTileLayout", json!(mode))?;
    Ok(json!({
        "mode": mode,
        "fullScreen": matches!(mode, "fullScreenLeft" | "fullScreenRight"),
    }))
}

/// 2. `window.mergeAll`：合并所有窗口为标签页并显示标签栏。
pub(super) fn window_merge_all(session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    session.tab_bar = Some(true);
    Ok(json!({
        "merged": true,
        "tabBarVisible": session.tab_bar_visible(),
        "tabs": session.tabs().count(),
        "active": session.tab_index(),
    }))
}

/// 3. `window.switch`：按序号或方向（next/prev）切换窗口/标签页。
pub(super) fn window_switch(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let count = session.tabs().count();
    let target = if let Some(idx) = index(args, "index") {
        if idx >= count {
            return Err(CommandError::BadArgs(format!("窗口序号越界: {idx}")));
        }
        idx
    } else {
        match text(args, "direction").unwrap_or("next") {
            "next" => (session.tab_index() + 1) % count,
            "prev" => {
                if session.tab_index() == 0 {
                    count - 1
                } else {
                    session.tab_index() - 1
                }
            }
            other => {
                return Err(CommandError::BadArgs(format!(
                    "direction 仅支持 next 或 prev，收到 {other}"
                )));
            }
        }
    };
    session.activate_tab(target)?;
    Ok(json!({
        "active": session.tab_index(),
        "tabs": session.tabs().count(),
    }))
}

/// 4. `window.tabMenu`：标签页菜单操作（close/closeOthers/moveToNewWindow）。
pub(super) fn window_tab_menu(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action")
        .ok_or_else(|| CommandError::BadArgs("缺少标签页动作 action".into()))?;
    let discard = flag(args, "discardChanges") == Some(true);
    if let Some(target_idx) = index(args, "index") {
        session.activate_tab(target_idx)?;
    }

    match action {
        "close" => {
            if session.is_dirty() && !discard {
                return Ok(json!({
                    "action": "close",
                    "closed": false,
                    "needsConfirmation": true,
                    "tabs": session.tabs().count(),
                    "active": session.tab_index(),
                }));
            }
            let closed = session.confirm_close_tab();
            Ok(json!({
                "action": "close",
                "closed": closed,
                "needsConfirmation": false,
                "tabs": session.tabs().count(),
                "active": session.tab_index(),
            }))
        }
        "closeOthers" => {
            let mut cur = session.tab_index();
            let has_dirty_other = session
                .tabs()
                .enumerate()
                .any(|(i, t)| i != cur && t.is_dirty());
            if has_dirty_other && !discard {
                return Ok(json!({
                    "action": "closeOthers",
                    "closedCount": 0,
                    "needsConfirmation": true,
                    "tabs": session.tabs().count(),
                    "active": cur,
                }));
            }
            let mut closed_count = 0usize;
            while session.tabs().count() > 1 {
                let victim = if cur == 0 { 1 } else { 0 };
                session.activate_tab(victim)?;
                if session.confirm_close_tab() {
                    closed_count += 1;
                    if victim < cur {
                        cur -= 1;
                    }
                } else {
                    break;
                }
            }
            session.activate_tab(cur)?;
            Ok(json!({
                "action": "closeOthers",
                "closedCount": closed_count,
                "needsConfirmation": false,
                "tabs": session.tabs().count(),
                "active": session.tab_index(),
            }))
        }
        "moveToNewWindow" => Ok(json!({
            "action": "moveToNewWindow",
            "detachedIndex": session.tab_index(),
            "tabs": session.tabs().count(),
            "windowRequested": true,
        })),
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 close/closeOthers/moveToNewWindow，收到 {other}"
        ))),
    }
}

/// 5. `app.openQuickEntry`：打开或关闭全局快捷输入小窗状态，可选带入草稿。
pub(super) fn app_open_quick_entry(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let current = session
        .preference("quickEntryWindow")
        .and_then(|v| v.get("open").and_then(Value::as_bool))
        .unwrap_or(false);
    let open = flag(args, "enabled").unwrap_or(!current);
    let draft = text(args, "draft").unwrap_or("");
    let state = json!({
        "open": open,
        "draft": draft,
    });
    session.set_preference("quickEntryWindow", state.clone())?;
    Ok(state)
}

/// 6. `pref.toolbarEffect`：设置工具栏按钮效果（glass/blur）。
pub(super) fn pref_toolbar_effect(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let effect = text(args, "effect")
        .ok_or_else(|| CommandError::BadArgs("缺少 effect 参数（glass/blur）".into()))?;
    if !matches!(effect, "glass" | "blur") {
        return Err(CommandError::BadArgs(format!(
            "effect 仅支持 glass 或 blur，收到 {effect}"
        )));
    }
    session.set_preference("toolbarEffect", json!(effect))?;
    Ok(json!({ "effect": effect }))
}

/// 7. `pref.language`：设置界面语言（15 种语言 + auto）。
pub(super) fn pref_language(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let lang =
        text(args, "language").ok_or_else(|| CommandError::BadArgs("缺少 language 参数".into()))?;
    if !LANGUAGES.contains(&lang) {
        return Err(CommandError::BadArgs(format!(
            "不支持的语言 {lang}，可用：{}",
            LANGUAGES.join("、")
        )));
    }
    session.set_preference("language", json!(lang))?;
    Ok(json!({ "language": lang }))
}

/// 8. `pref.weekStart`：设置一周起始日（system/sunday..saturday）。
pub(super) fn pref_week_start(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let day = text(args, "day").ok_or_else(|| CommandError::BadArgs("缺少 day 参数".into()))?;
    if !WEEK_STARTS.contains(&day) {
        return Err(CommandError::BadArgs(format!(
            "不支持的周起始日 {day}，可用：{}",
            WEEK_STARTS.join("、")
        )));
    }
    session.set_preference("weekStart", json!(day))?;
    Ok(json!({ "day": day }))
}

/// 9. `pref.autoOpenAgent`：打开文件时是否自动显示智能体面板。
pub(super) fn pref_auto_open_agent(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let cur = session
        .preference("autoOpenAgent")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    session.set_preference("autoOpenAgent", json!(enabled))?;
    Ok(json!({ "enabled": enabled }))
}

/// 10. `pref.spellCheck`：键入时检查拼写开关。
pub(super) fn pref_spell_check(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let cur = session
        .preference("spellCheck")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    session.set_preference("spellCheck", json!(enabled))?;
    Ok(json!({ "enabled": enabled }))
}
