//! macOS 顶部菜单栏。内容取自 [`App::menus`]，点菜单或按快捷键都变成 [`Action`]，
//! 和窗口里的按钮走同一条路。
//!
//! 只在 macOS 上编译。Windows 上 muda 挂菜单的 `init_for_hwnd` 是 unsafe 函数，
//! 本工作区禁用 unsafe，所以 Windows 继续用窗口里的菜单栏。
//!
//! 不带 ⌘/⌥ 的快捷键（Tab、Enter、空格、删除）不交给系统菜单：系统菜单会在
//! 输入框之前把它们抢走，打字时就没法换行、删字了。这些键只写在菜单文字里，
//! 由窗口自己处理。光标在输入框里时，撤销、删除这类菜单项暂时变灰，
//! 对应的键就会落到输入框里。

use crate::{Action, App, MenuItem as Item, Shortcut};
use eframe::egui;
use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{AboutMetadata, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

/// 挂在系统上的菜单。必须在主线程上创建和使用。
pub struct NativeMenu {
    /// 菜单对象要一直活着，否则系统菜单会被释放。
    _menu: Menu,
    /// 和 [`App::menus`] 里的条目一一对应，顺序相同。
    entries: Vec<Slot>,
    events: Receiver<MenuId>,
}

struct Slot {
    id: String,
    item: MenuItem,
    action: Action,
    enabled: bool,
}

fn code(key: egui::Key) -> Option<Code> {
    use egui::Key as K;
    Some(match key {
        K::A => Code::KeyA,
        K::B => Code::KeyB,
        K::C => Code::KeyC,
        K::D => Code::KeyD,
        K::F => Code::KeyF,
        K::I => Code::KeyI,
        K::M => Code::KeyM,
        K::N => Code::KeyN,
        K::O => Code::KeyO,
        K::R => Code::KeyR,
        K::S => Code::KeyS,
        K::U => Code::KeyU,
        K::Y => Code::KeyY,
        K::Z => Code::KeyZ,
        K::Num0 => Code::Digit0,
        K::Equals => Code::Equal,
        K::Minus => Code::Minus,
        K::Slash => Code::Slash,
        K::CloseBracket => Code::BracketRight,
        K::OpenBracket => Code::BracketLeft,
        K::Enter => Code::Enter,
        K::Backspace => Code::Backspace,
        K::Delete => Code::Delete,
        K::Tab => Code::Tab,
        K::Space => Code::Space,
        K::ArrowUp => Code::ArrowUp,
        K::ArrowDown => Code::ArrowDown,
        K::ArrowLeft => Code::ArrowLeft,
        K::ArrowRight => Code::ArrowRight,
        _ => return None,
    })
}

fn accelerator(shortcut: Shortcut) -> Option<Accelerator> {
    let mut mods = Modifiers::empty();
    if shortcut.modifiers.command || shortcut.modifiers.mac_cmd {
        mods |= Modifiers::META;
    }
    if shortcut.modifiers.shift {
        mods |= Modifiers::SHIFT;
    }
    if shortcut.modifiers.alt {
        mods |= Modifiers::ALT;
    }
    if shortcut.modifiers.ctrl {
        mods |= Modifiers::CONTROL;
    }
    Some(Accelerator::new(mods, code(shortcut.key)?))
}

/// 不交给系统的按键写进菜单文字，例如「子主题（Tab）」。
fn plain_hint(key: egui::Key, shift: bool) -> String {
    let name = match key {
        egui::Key::Tab => "Tab",
        egui::Key::Enter => "↩",
        egui::Key::Space => "空格",
        egui::Key::Backspace => "⌫",
        other => other.name(),
    };
    if shift {
        format!("⇧{name}")
    } else {
        name.to_string()
    }
}

impl NativeMenu {
    /// 建好菜单并挂到系统菜单栏上。`wake` 在菜单被点时调用，用来叫醒界面。
    pub fn install(app: &App, wake: impl Fn() + Send + Sync + 'static) -> muda::Result<Self> {
        let menu = Menu::new();

        // 第一个子菜单在 macOS 上就是以应用名命名的那一个。
        let app_menu = Submenu::new("Mindmap", true);
        let about = AboutMetadata {
            name: Some("Mindmap".into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            ..Default::default()
        };
        let quit = MenuItem::with_id(
            MenuId::new("quit"),
            "退出 Mindmap",
            true,
            Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
        );
        app_menu.append_items(&[
            &PredefinedMenuItem::about(Some("关于 Mindmap"), Some(about)),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(Some("服务")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("隐藏 Mindmap")),
            &PredefinedMenuItem::hide_others(Some("隐藏其他")),
            &PredefinedMenuItem::show_all(Some("全部显示")),
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        menu.append(&app_menu)?;

        let window = Submenu::new("窗口", true);
        let mut entries = Vec::new();
        for (m, group) in app.menus().iter().enumerate() {
            let submenu = Submenu::new(group.title, true);
            for (i, item) in group.items.iter().enumerate() {
                match item {
                    Item::Separator => submenu.append(&PredefinedMenuItem::separator())?,
                    Item::Entry(entry) => {
                        let (label, accel) = match entry.shortcut {
                            Some(s) if s.is_plain() => (
                                format!(
                                    "{}（{}）",
                                    entry.label,
                                    plain_hint(s.key, s.modifiers.shift)
                                ),
                                None,
                            ),
                            Some(s) => (entry.label.to_string(), accelerator(s)),
                            None => (entry.label.to_string(), None),
                        };
                        let id = format!("{m}.{i}");
                        let native =
                            MenuItem::with_id(MenuId::new(&id), label, entry.enabled, accel);
                        // 沿用系统的窗口菜单，动作仍由统一的命令入口处理。
                        if matches!(entry.action, Action::Minimize) {
                            window.append(&native)?;
                        } else {
                            submenu.append(&native)?;
                        }
                        entries.push(Slot {
                            id,
                            item: native,
                            action: entry.action.clone(),
                            enabled: entry.enabled,
                        });
                    }
                }
            }
            menu.append(&submenu)?;
        }

        window.append(&PredefinedMenuItem::maximize(Some("缩放")))?;
        menu.append(&window)?;
        window.set_as_windows_menu_for_nsapp();

        menu.init_for_nsapp();

        let (sender, events) = channel();
        let sender = Mutex::new(sender);
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Ok(sender) = sender.lock() {
                let _ = sender.send(event.id);
            }
            wake();
        })));

        Ok(Self {
            _menu: menu,
            entries,
            events,
        })
    }

    /// 取出用户点过的菜单项。
    pub fn take_actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        while let Ok(id) = self.events.try_recv() {
            if id.as_ref() == "quit" {
                actions.push(Action::Quit);
                continue;
            }
            if let Some(slot) = self.entries.iter().find(|slot| slot.id == id.as_ref()) {
                actions.push(slot.action.clone());
            }
        }
        actions
    }

    /// 每帧调用：按当前状态更新可用与否，以及带画布序号的动作。
    pub fn update(&mut self, app: &App) {
        let typing = app.is_typing();
        let entries = app
            .menus()
            .into_iter()
            .flat_map(|menu| menu.items)
            .filter_map(|item| match item {
                Item::Entry(entry) => Some(entry),
                Item::Separator => None,
            });
        for (slot, entry) in self.entries.iter_mut().zip(entries) {
            let enabled = entry.enabled && (entry.while_typing || !typing);
            if slot.enabled != enabled {
                slot.item.set_enabled(enabled);
                slot.enabled = enabled;
            }
            slot.action = entry.action;
        }
    }
}
