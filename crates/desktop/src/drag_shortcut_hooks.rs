//! P1 攻坚桌面接线 hook（W5，全部为新增独立函数，不改动既有逻辑行）：
//!
//! - #354 `sheet.move`：标签拖动落点 → 目标索引换算与执行入口 `move_sheet_from_drag`；
//! - #532 `pref.shortcuts`：`custom_shortcut_bindings` 读取偏好存储的自定义快捷键映射，
//!   交给按键分派合并（合并规则：自定义覆盖同命令默认键位，解析失败的条目跳过并计入 dropped）；
//! - #48 `import.dragFolder`：拖放路径分类 `classify_dropped_path`（目录 / xmind 文件 / 普通文件）。
//!
//! 接线状态说明：
//! - 已有接线：egui 拖放事件在 `lib.rs` 已按相同规则分派到 import.dragFolder/import.dragFile；
//!   这里的 `classify_dropped_path` 把同一判定独立成可测试函数，后续接线改动可直接复用。
//! - 按键分派读取偏好：`handle_shortcuts` 的合并点是 `modifier_shortcuts()`；为避免改动既有行，
//!   本模块提供 `custom_shortcut_bindings`，接线时把返回值并入分派循环即可（README 记录于工作日志）。
//! - 标签拖动：标签条 UI 目前只有点按切换；`move_sheet_from_drag` 提供拖动落点换算，
//!   等标签条支持拖动手势后直接调用（引擎命令 `sheet.move` 已完整实现并可撤销）。

use eframe::egui::{Key, Modifiers};
use serde_json::Value;
use std::path::Path;

/// 拖放路径分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DroppedPathKind {
    /// 目录 → `import.dragFolder`
    Folder,
    /// `.xmind` 文档 → 直接打开
    XmindFile,
    /// 其他文件 → `import.dragFile`（附件）
    OtherFile,
    /// 路径不存在或无法判定
    Unknown,
}

/// 与 `lib.rs` 既有拖放处理一致的分类判定，独立成函数供接线复用与测试。
pub fn classify_dropped_path(path: &Path) -> DroppedPathKind {
    let is_xmind = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xmind"));
    if is_xmind {
        return DroppedPathKind::XmindFile;
    }
    if path.is_dir() {
        return DroppedPathKind::Folder;
    }
    if path.is_file() {
        return DroppedPathKind::OtherFile;
    }
    DroppedPathKind::Unknown
}

/// 标签拖动落点换算：把「从 from 拖到 target_index」换算为 `sheet.move` 的目标下标。
/// `sheet.move` 的语义是「先取走再插入」，所以向后拖（to > from）时目标下标要减一；
/// 这是和标签条「落在第几格」直觉一致的换算。越界时钳制到末位。
pub fn sheet_move_drag_target(from: usize, drop_slot: usize, sheet_count: usize) -> Option<usize> {
    if sheet_count == 0 || from >= sheet_count {
        return None;
    }
    let last = sheet_count - 1;
    let slot = drop_slot.min(last);
    Some(if slot > from { slot - 1 } else { slot })
}

/// 组合结果：能换算出目标下标且确实移动时，调用方执行
/// `session.run("sheet.move", json!({"sheet": from, "index": target}))`。
/// 本函数只返回参数，不直接执行——执行走命令注册表，撤销重做才一致。
pub fn sheet_move_drag_args(from: usize, drop_slot: usize, sheet_count: usize) -> Option<Value> {
    let index = sheet_move_drag_target(from, drop_slot, sheet_count)?;
    if index == from {
        return None;
    }
    Some(serde_json::json!({ "sheet": from, "index": index }))
}

/// 把 `pref.shortcuts` 录入的键位字符串（如 `Cmd+Shift+Z`）解析为 egui 按键。
/// 修饰键接受 Cmd/Ctrl/Alt/Shift（大小写不敏感），键名接受单字符、F1-F24、
/// Tab/Enter/Space/Escape/Delete/Backspace/方向键。解析失败返回 None。
pub fn parse_shortcut_text(text: &str) -> Option<(Modifiers, Key)> {
    let mut modifiers = Modifiers::NONE;
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let key_name = parts.pop()?;
    for part in parts {
        if part.is_empty() {
            return None;
        }
        match part.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" | "super" => modifiers.command = true,
            "ctrl" | "control" => modifiers.ctrl = true,
            "alt" | "option" | "opt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            _ => return None,
        }
    }
    let key = parse_key_name(key_name)?;
    Some((modifiers, key))
}

fn parse_key_name(name: &str) -> Option<Key> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.len() == 1 {
        let c = lower.chars().next()?;
        if c.is_ascii_alphabetic() {
            return letter_key(c);
        }
        if c.is_ascii_digit() {
            return digit_key(c);
        }
        return symbol_key(c);
    }
    if let Some(num) = lower.strip_prefix('f')
        && let Ok(n) = num.parse::<u8>()
    {
        return function_key(n);
    }
    Some(match lower.as_str() {
        "tab" => Key::Tab,
        "enter" | "return" => Key::Enter,
        "space" => Key::Space,
        "escape" | "esc" => Key::Escape,
        "delete" => Key::Delete,
        "backspace" => Key::Backspace,
        "arrowup" | "up" => Key::ArrowUp,
        "arrowdown" | "down" => Key::ArrowDown,
        "arrowleft" | "left" => Key::ArrowLeft,
        "arrowright" | "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "insert" => Key::Insert,
        _ => return None,
    })
}

fn letter_key(c: char) -> Option<Key> {
    Some(match c {
        'a' => Key::A,
        'b' => Key::B,
        'c' => Key::C,
        'd' => Key::D,
        'e' => Key::E,
        'f' => Key::F,
        'g' => Key::G,
        'h' => Key::H,
        'i' => Key::I,
        'j' => Key::J,
        'k' => Key::K,
        'l' => Key::L,
        'm' => Key::M,
        'n' => Key::N,
        'o' => Key::O,
        'p' => Key::P,
        'q' => Key::Q,
        'r' => Key::R,
        's' => Key::S,
        't' => Key::T,
        'u' => Key::U,
        'v' => Key::V,
        'w' => Key::W,
        'x' => Key::X,
        'y' => Key::Y,
        'z' => Key::Z,
        _ => return None,
    })
}

fn digit_key(c: char) -> Option<Key> {
    Some(match c {
        '0' => Key::Num0,
        '1' => Key::Num1,
        '2' => Key::Num2,
        '3' => Key::Num3,
        '4' => Key::Num4,
        '5' => Key::Num5,
        '6' => Key::Num6,
        '7' => Key::Num7,
        '8' => Key::Num8,
        '9' => Key::Num9,
        _ => return None,
    })
}

fn symbol_key(c: char) -> Option<Key> {
    Some(match c {
        '-' => Key::Minus,
        '=' => Key::Equals,
        '+' => Key::Plus,
        '[' => Key::OpenBracket,
        ']' => Key::CloseBracket,
        '\\' => Key::Backslash,
        '/' => Key::Slash,
        ',' => Key::Comma,
        '.' => Key::Period,
        ';' => Key::Semicolon,
        '\'' => Key::Quote,
        '`' => Key::Backtick,
        _ => return None,
    })
}

fn function_key(n: u8) -> Option<Key> {
    Some(match n {
        1 => Key::F1,
        2 => Key::F2,
        3 => Key::F3,
        4 => Key::F4,
        5 => Key::F5,
        6 => Key::F6,
        7 => Key::F7,
        8 => Key::F8,
        9 => Key::F9,
        10 => Key::F10,
        11 => Key::F11,
        12 => Key::F12,
        13 => Key::F13,
        14 => Key::F14,
        15 => Key::F15,
        16 => Key::F16,
        17 => Key::F17,
        18 => Key::F18,
        19 => Key::F19,
        20 => Key::F20,
        21 => Key::F21,
        22 => Key::F22,
        23 => Key::F23,
        24 => Key::F24,
        _ => return None,
    })
}

/// 自定义快捷键解析后的绑定（键位 → 命令 ID）。
#[derive(Clone, Debug, PartialEq)]
pub struct CustomShortcutBinding {
    pub modifiers: Modifiers,
    pub key: Key,
    pub command: String,
}

/// 读取偏好存储 `customShortcuts` 的自定义键位映射（`pref.shortcuts` 写入的格式：
/// `{"bindings": {"<command-id>": "<键位文本>"}}` 或顶层 `{"<command-id>": "<键位文本>"}`）。
/// 返回 (生效绑定, 跳过条目数)。解析失败、键位为空的条目跳过，绝不让坏配置拖垮分派。
pub fn custom_shortcut_bindings(prefs: Option<&Value>) -> (Vec<CustomShortcutBinding>, usize) {
    let mut out = Vec::new();
    let mut dropped = 0usize;
    let Some(prefs) = prefs else {
        return (out, dropped);
    };
    let map = prefs
        .get("bindings")
        .and_then(Value::as_object)
        .or_else(|| prefs.as_object());
    let Some(map) = map else {
        return (out, dropped);
    };
    for (command, value) in map {
        let Some(text) = value.as_str().filter(|s| !s.trim().is_empty()) else {
            dropped += 1;
            continue;
        };
        match parse_shortcut_text(text) {
            Some((modifiers, key)) => out.push(CustomShortcutBinding {
                modifiers,
                key,
                command: command.clone(),
            }),
            None => dropped += 1,
        }
    }
    // 修饰键多的排前面，避免 ⇧⌘Z 被 ⌘Z 抢走（与菜单分派同一约定）。
    out.sort_by_key(|b| {
        std::cmp::Reverse(
            u8::from(b.modifiers.command)
                + u8::from(b.modifiers.shift)
                + u8::from(b.modifiers.alt)
                + u8::from(b.modifiers.ctrl),
        )
    });
    (out, dropped)
}

/// 系统剪贴板读取结果（P1 #49 import.pasteContent 平台层 hook）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPayload {
    /// 剪贴板里是文本
    Text(String),
    /// 剪贴板里是图像字节（PNG 编码）与格式
    Image { bytes: Vec<u8>, format: String },
    /// 剪贴板为空
    Empty,
    /// 平台能力不可用（headless/权限），附原因
    Unavailable(String),
}

/// 读取系统剪贴板内容（import.pasteContent 无参数形态的平台层入口）。
///
/// 桌面接线状态：独立 hook 函数，文本走平台剪贴板命令真实读取
/// （macOS pbpaste / Windows powershell Get-Clipboard / Linux xclip|xsel|wl-paste）；
/// 图像剪贴板在 macOS 经 osascript 提取 PNG 字节、其余平台如实回报 Unavailable，
/// 绝不伪造空内容假装成功。GUI 集成（eframe/egui 的 paste 事件）接线留待窗口层，
/// 此函数独立可测、可经命令面板调用。
pub fn read_system_clipboard() -> ClipboardPayload {
    read_clipboard_text().map_or_else(
        || {
            ClipboardPayload::Unavailable(
                "系统剪贴板文本读取不可用（headless 或缺少剪贴板工具）".into(),
            )
        },
        |text| {
            if text.is_empty() {
                // 文本为空时尝试图像
                match read_clipboard_image() {
                    Some(img) => img,
                    None => ClipboardPayload::Empty,
                }
            } else {
                ClipboardPayload::Text(text)
            }
        },
    )
}

fn run_capture(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn read_clipboard_text() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = run_capture("/usr/bin/pbpaste", &[])?;
        Some(String::from_utf8_lossy(&out).into_owned())
    }
    #[cfg(target_os = "windows")]
    {
        let out = run_capture("powershell", &["-NoProfile", "-Command", "Get-Clipboard"])?;
        Some(String::from_utf8_lossy(&out).trim_end().to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for (prog, args) in [
            ("wl-paste", vec!["--no-newline"]),
            ("xclip", vec!["-selection", "clipboard", "-o"]),
            ("xsel", vec!["--clipboard", "--output"]),
        ] {
            if let Some(out) = run_capture(prog, &args) {
                return Some(String::from_utf8_lossy(&out).into_owned());
            }
        }
        None
    }
}

fn read_clipboard_image() -> Option<ClipboardPayload> {
    #[cfg(target_os = "macos")]
    {
        // osascript 读剪贴板 PNG 类；无图像时脚本失败自然回落 None
        let script = "try\nset the clipboard to (the clipboard as «class PNGf»)\nreturn (the clipboard as «class PNGf»)\non error\nreturn \"\"\nend try";
        let out = run_capture("/usr/bin/osascript", &["-e", script])?;
        if out.len() > 8 && out.starts_with(&[0x89, b'P', b'N', b'G']) {
            return Some(ClipboardPayload::Image {
                bytes: out,
                format: "png".into(),
            });
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(test)]
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sheet_drag_target_forward_backward_and_clamp() {
        // 向后拖：落点 2 格换算成取走后的插入下标 1
        assert_eq!(sheet_move_drag_target(0, 2, 3), Some(1));
        // 向前拖：落点 0 即插入 0
        assert_eq!(sheet_move_drag_target(2, 0, 3), Some(0));
        // 越界钳制到末位
        assert_eq!(sheet_move_drag_target(0, 99, 3), Some(1));
        // 无效源返回 None
        assert_eq!(sheet_move_drag_target(5, 0, 3), None);
        assert_eq!(sheet_move_drag_target(0, 0, 0), None);
        // 原位不产生命令
        assert_eq!(sheet_move_drag_args(1, 1, 3), None);
        assert_eq!(
            sheet_move_drag_args(2, 0, 3),
            Some(json!({ "sheet": 2, "index": 0 }))
        );
    }

    #[test]
    fn shortcut_text_parses_modifiers_and_keys() {
        let (mods, key) = parse_shortcut_text("Cmd+Shift+Z").unwrap();
        assert!(mods.command && mods.shift && key == Key::Z);
        let (mods, key) = parse_shortcut_text("Ctrl+Alt+F5").unwrap();
        assert!(mods.ctrl && mods.alt && key == Key::F5);
        let (_, key) = parse_shortcut_text("Shift+Enter").unwrap();
        assert_eq!(key, Key::Enter);
        let (mods, key) = parse_shortcut_text("cmd+-").unwrap();
        assert!(mods.command && key == Key::Minus);
        assert!(parse_shortcut_text("Bogus+X").is_none());
        assert!(parse_shortcut_text("Cmd+").is_none());
        assert!(parse_shortcut_text("Cmd+NotAKey").is_none());
    }

    #[test]
    fn custom_bindings_read_prefs_and_skip_broken_entries() {
        let prefs = json!({
            "bindings": {
                "edit.undo": "Cmd+Shift+Z",
                "topic.addChild": "Cmd+T",
                "broken": "Nonsense+",
                "empty": ""
            }
        });
        let (bindings, dropped) = custom_shortcut_bindings(Some(&prefs));
        assert_eq!(bindings.len(), 2);
        assert_eq!(dropped, 2);
        // 修饰键多的排前面
        assert_eq!(bindings[0].command, "edit.undo");
        assert!(bindings[0].modifiers.shift);
        // 顶层平铺格式也接受
        let flat = json!({ "edit.redo": "Cmd+Y" });
        let (flat_bindings, _) = custom_shortcut_bindings(Some(&flat));
        assert_eq!(flat_bindings.len(), 1);
        assert_eq!(flat_bindings[0].command, "edit.redo");
        let (none, dropped) = custom_shortcut_bindings(None);
        assert!(none.is_empty() && dropped == 0);
    }
}
