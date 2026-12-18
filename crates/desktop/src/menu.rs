//! 菜单的内容：每一项对应一个 [`Action`]，动作再落到引擎命令或窗口动作上。
//!
//! 同一份菜单有两种画法：macOS 上交给系统顶部菜单栏（`native_menu`），
//! 其他系统画在窗口顶部（egui 菜单栏）。带修饰键的快捷键也从这里取，
//! 菜单上写的和实际按的永远一致。

use crate::{Action, App};
use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use mm_format_xmind::Access;

/// 一个快捷键。`modifiers.command` 在 macOS 上是 ⌘，其他系统是 Ctrl。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Shortcut {
    const fn new(modifiers: Modifiers, key: Key) -> Self {
        Self { modifiers, key }
    }

    /// 不带 ⌘/Ctrl/⌥ 的按键（Tab、Enter、空格……）。这类键在输入框里也要用，
    /// 不能交给系统菜单去抢，只写在菜单文字里提示，由窗口自己处理。
    pub fn is_plain(&self) -> bool {
        !(self.modifiers.command || self.modifiers.alt || self.modifiers.ctrl)
    }

    pub fn egui(&self) -> KeyboardShortcut {
        KeyboardShortcut::new(self.modifiers, self.key)
    }

    /// 修饰键越多越要先匹配，否则 ⇧⌘Z 会被 ⌘Z 抢走。
    fn weight(&self) -> u8 {
        u8::from(self.modifiers.command)
            + u8::from(self.modifiers.shift)
            + u8::from(self.modifiers.alt)
            + u8::from(self.modifiers.ctrl)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuEntry {
    pub label: &'static str,
    pub action: Action,
    pub shortcut: Option<Shortcut>,
    pub enabled: bool,
    /// 光标在输入框里时这一项是否仍然有效。撤销、删除这类键在输入框里
    /// 应该由输入框自己处理，所以为假。
    pub while_typing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    Entry(MenuEntry),
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: &'static str,
    pub items: Vec<MenuItem>,
}

impl Menu {
    pub fn entries(&self) -> impl Iterator<Item = &MenuEntry> {
        self.items.iter().filter_map(|item| match item {
            MenuItem::Entry(entry) => Some(entry),
            MenuItem::Separator => None,
        })
    }
}

impl Action {
    /// 这个动作调用的引擎命令。纯窗口动作返回 `None`。
    pub fn command(&self) -> Option<&'static str> {
        Some(match self {
            Action::PrevTab => "window.prevTab",
            Action::NextTab => "window.nextTab",
            Action::NewTab => "file.newTab",
            Action::ActivateTab(_) => "file.newTab",
            Action::CloseWindow => "file.closeWindow",
            Action::New => "file.new",
            Action::ClearRecent => "file.clearRecent",
            Action::OpenHome => "file.openHome",
            Action::OpenRecent => "file.openRecent",
            Action::Open | Action::OpenPath(_) => "file.open",
            Action::Save => "file.save",
            Action::SaveAs => "file.saveAs",
            Action::RemoveAttachment => "attachment.remove",
            Action::SaveAttachment => "export.saveAttachment",
            Action::PreviewImage => "image.preview",
            Action::SaveTopicImage => "export.saveTopicImage",
            Action::ExportPng => "export.png",
            Action::ExportJpeg => "export.jpeg",
            Action::ExportSvg => "file.export.svg",
            Action::ExportMarkdown => "export.markdown",
            Action::ExportOpml => "export.opml",
            Action::Undo => "edit.undo",
            Action::Redo => "edit.redo",
            Action::AlignLeft => "topic.alignLeft",
            Action::AlignCenter => "topic.alignCenter",
            Action::AlignRight => "topic.alignRight",
            Action::AlignTop => "topic.alignTop",
            Action::AlignMiddle => "topic.alignMiddle",
            Action::DistributeV => "topic.distributeV",
            Action::DistributeH => "topic.distributeH",
            Action::AlignBottom => "topic.alignBottom",
            Action::AddFloating => "topic.addFloating",
            Action::AddChild => "topic.addChild",
            Action::AddSibling { .. } => "topic.addSibling",
            Action::AddParent => "topic.addParent",
            Action::Delete => "topic.delete",
            Action::DeleteSingle => "edit.deleteSingleTopic",
            Action::Duplicate => "edit.duplicate",
            Action::MoveUp => "topic.moveUp",
            Action::MoveDown => "topic.moveDown",
            Action::MoveLeft => "topic.moveLeft",
            Action::MoveRight => "topic.moveRight",
            Action::ToggleFold => "topic.setFolded",
            Action::ToggleFoldAll => "view.toggleFoldAll",
            Action::FontSizeUp => "text.fontSizeUp",
            Action::FontSizeDown => "text.fontSizeDown",
            Action::Bold => "text.bold",
            Action::Italic => "text.italic",
            Action::Underline => "text.underline",
            Action::Cut => "edit.cut",
            Action::Copy => "edit.copy",
            Action::Paste => "edit.paste",
            Action::CopyStyle => "edit.copyStyle",
            Action::PasteStyle => "edit.pasteStyle",
            Action::KeepTextOnly => "edit.keepTextOnly",
            Action::UpdateSameLevel => "style.updateSameLevel",
            Action::UpdateSameType => "style.updateSameType",
            Action::UpdateSubtopics => "style.updateSubtopics",
            Action::ResetStyle => "edit.resetStyle",
            Action::StartEdit => "topic.setTitle",
            Action::EditRelationship => "rel.editTitle",
            Action::PreviousSheet => "sheet.prev",
            Action::NextSheet => "sheet.next",
            Action::CopySheet(_) => "sheet.copy",
            Action::PasteSheet(_) => "sheet.paste",
            Action::DuplicateSheet(_) => "sheet.duplicate",
            Action::AddSheet => "sheet.add",
            Action::RemoveSheet(_) => "sheet.remove",
            Action::RenameSheet(_) => "sheet.rename",
            Action::GoToCentral => "edit.goToCentral",
            Action::ToggleCounts => "map.topicCount",
            Action::ToolbarStyle(_) => "view.toolbarStyle",
            Action::ToggleBeginner => "view.beginnerMode",
            Action::ToggleAddTopicButton => "pref.addTopicButton",
            Action::ToggleAlwaysGuideline => "pref.guideline",
            Action::ToggleGuideline => "topic.smartGuideline",
            Action::ShowBranchOnly => "view.showBranchOnly",
            Action::ToggleOverview => "map.overview",
            Action::ToggleTabBar => "view.tabBar",
            Action::ToggleSheetBar => "view.sheetBar",
            Action::ZoomIn => "view.zoomIn",
            Action::ZoomOut => "view.zoomOut",
            Action::ZoomReset => "view.actualSize",
            Action::FitScreen => "view.fitMap",
            Action::WindowList => "window.list",
            Action::ZoomWindow => "window.zoom",
            Action::Minimize => "window.minimize",
            Action::MinimizeAll => "window.minimizeAll",
            Action::BringAllFront => "window.bringAllFront",
            Action::PitchPresent => "pitch.present",
            Action::PitchWindowed => "pitch.presentWindowed",
            Action::ToggleZen => "zen.toggle",
            Action::ToggleFullScreen => "view.fullScreen",
            Action::ToggleStatusBar => "view.statusBar",
            Action::ToggleOutline => "view.navPanel.topic",
            Action::ToggleNotes => "view.navPanel.notes",
            Action::ToggleTags => "view.navPanel.markers",
            Action::TogglePanel => "view.formatPanel.style",
            Action::ColorThemePanel => "view.formatPanel.colorTheme",
            Action::MarkerPanel => "view.markerPanel",
            Action::MapPanel => "view.formatPanel.map",
            Action::Outliner => "view.outliner",
            Action::MindMap => "view.mindMap",
            Action::SwitchRepresentation => "view.switchMapOutliner",
            Action::SelectAll => "select.all",
            Action::SelectDescendants => "select.descendants",
            Action::SelectSiblings => "select.siblings",
            Action::SelectLevel => "select.sameLevel",
            Action::SelectFloating => "select.floating",
            Action::SelectSummaries => "select.summaries",
            Action::SelectRelationships => "select.relationships",
            Action::SelectImages => "select.images",
            Action::SelectCallouts => "select.callouts",
            Action::Find => "edit.findReplace",
            Action::Preferences => "app.preferences",
            Action::KeyAssist => "tools.keyAssist",
            Action::About => "app.about",
            Action::Quit => "app.quit",
            Action::SwitchSheet(_) => {
                return None;
            }
            // W8：纯窗口交互动作，不对应引擎命令。
            Action::ZoneTool => {
                return None;
            }
        })
    }
}

const NONE: Modifiers = Modifiers::NONE;
const CMD: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;

fn mods(command: bool, shift: bool, alt: bool) -> Modifiers {
    Modifiers {
        alt,
        shift,
        command,
        mac_cmd: false,
        ctrl: false,
    }
}

impl App {
    /// 当前状态下的整套菜单。可用与否随选中、只读、能否撤销而变。
    pub fn menus(&self) -> Vec<Menu> {
        let editable = matches!(self.session.access(), Access::Editable);
        let selected = self.selected_key().is_some();
        let edit_topic = editable && selected;
        let can_align = editable
            && !self.session.view().outliner
            && self.multiple.len() >= 2
            && self.multiple.iter().all(|&key| {
                self.session
                    .doc()
                    .topic(key)
                    .is_some_and(|t| matches!(t.slot(), mm_model::Slot::Aux(k) if k=="detached"))
            });
        let several_sheets = self.session.doc().sheets().len() > 1;
        let sheet = self.sheet;

        let entry = |label, action, shortcut: Option<Shortcut>, enabled, while_typing| {
            let enabled = enabled
                && (self.session.view().zen.is_none()
                    || !matches!(
                        action,
                        Action::Outliner
                            | Action::SwitchRepresentation
                            | Action::ToggleFullScreen
                            | Action::TogglePanel
                            | Action::ToggleOverview
                            | Action::ToggleOutline
                            | Action::ToggleNotes
                            | Action::ToggleTags
                            | Action::ToggleSheetBar
                            | Action::ToggleTabBar
                            | Action::ToggleStatusBar
                            | Action::ToggleBeginner
                            | Action::MapPanel
                            | Action::MarkerPanel
                            | Action::ColorThemePanel
                            | Action::ToolbarStyle(_)
                    ));
            MenuItem::Entry(MenuEntry {
                label,
                action,
                shortcut,
                enabled,
                while_typing,
            })
        };
        let key = |modifiers, key| Some(Shortcut::new(modifiers, key));

        vec![
            Menu {
                title: "文件",
                items: vec![
                    entry("新建", Action::New, key(CMD, Key::N), true, true),
                    entry(
                        "关闭当前标签页或窗口",
                        Action::CloseWindow,
                        key(CMD, Key::W),
                        true,
                        true,
                    ),
                    entry("新建标签页", Action::NewTab, key(CMD, Key::T), true, true),
                    entry(
                        "打开主页",
                        Action::OpenHome,
                        key(
                            if cfg!(target_os = "windows") {
                                CMD
                            } else {
                                CMD | SHIFT
                            },
                            Key::H,
                        ),
                        true,
                        false,
                    ),
                    entry("最近打开…", Action::OpenRecent, None, true, false),
                    entry("打开…", Action::Open, key(CMD, Key::O), true, true),
                    MenuItem::Separator,
                    entry("保存", Action::Save, key(CMD, Key::S), editable, true),
                    entry(
                        "另存为…",
                        Action::SaveAs,
                        key(CMD | SHIFT, Key::S),
                        true,
                        true,
                    ),
                    MenuItem::Separator,
                    entry(
                        "另存附件…",
                        Action::SaveAttachment,
                        None,
                        editable
                            && self
                                .selected_topic()
                                .and_then(mm_session::commands::attachment_entry)
                                .is_some(),
                        false,
                    ),
                    entry(
                        "预览图片",
                        Action::PreviewImage,
                        None,
                        self.selected_topic()
                            .and_then(mm_session::commands::topic_image_entry)
                            .is_some(),
                        false,
                    ),
                    entry(
                        "另存主题图片…",
                        Action::SaveTopicImage,
                        None,
                        editable
                            && self
                                .selected_topic()
                                .and_then(mm_session::commands::topic_image_entry)
                                .is_some(),
                        false,
                    ),
                    entry("导出 PNG…", Action::ExportPng, None, true, true),
                    entry("导出 JPEG…", Action::ExportJpeg, None, true, true),
                    entry("导出 SVG…", Action::ExportSvg, None, true, true),
                    entry("导出 Markdown…", Action::ExportMarkdown, None, true, true),
                    entry("导出 OPML…", Action::ExportOpml, None, true, true),
                    entry(
                        "偏好设置…",
                        Action::Preferences,
                        key(CMD, Key::Comma),
                        true,
                        false,
                    ),
                    entry(
                        "快捷键助手…",
                        Action::KeyAssist,
                        key(Modifiers::CTRL | SHIFT, Key::Slash),
                        true,
                        false,
                    ),
                    entry("关于 Mindmap", Action::About, None, true, true),
                    entry("退出", Action::Quit, key(CMD, Key::Q), true, true),
                ],
            },
            Menu {
                title: "编辑",
                items: vec![
                    entry(
                        "撤销",
                        Action::Undo,
                        key(CMD, Key::Z),
                        self.session.can_undo(),
                        false,
                    ),
                    entry(
                        "重做",
                        Action::Redo,
                        key(CMD | SHIFT, Key::Z),
                        self.session.can_redo(),
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        if self.relationships.len() == 1 {
                            "编辑联系标题"
                        } else {
                            "编辑标题"
                        },
                        if self.relationships.len() == 1 {
                            Action::EditRelationship
                        } else {
                            Action::StartEdit
                        },
                        key(NONE, Key::Space),
                        edit_topic || (editable && self.relationships.len() == 1),
                        false,
                    ),
                    entry(
                        "剪切",
                        Action::Cut,
                        key(CMD, Key::X),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "拷贝",
                        Action::Copy,
                        key(CMD, Key::C),
                        self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "粘贴",
                        Action::Paste,
                        key(CMD, Key::V),
                        edit_topic && self.session.has_copied_topics(),
                        false,
                    ),
                    entry(
                        "拷贝样式",
                        Action::CopyStyle,
                        key(mods(true, false, true), Key::C),
                        selected && self.selection_count() == 1,
                        false,
                    ),
                    entry(
                        "粘贴样式",
                        Action::PasteStyle,
                        key(mods(true, false, true), Key::V),
                        editable && self.selection_count() > 0 && self.session.has_copied_style(),
                        false,
                    ),
                    entry(
                        "只保留文本",
                        Action::KeepTextOnly,
                        key(mods(true, true, false), Key::Minus),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "复制主题",
                        Action::Duplicate,
                        key(CMD, Key::D),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "移除附件",
                        Action::RemoveAttachment,
                        None,
                        editable
                            && self
                                .selected_topic()
                                .and_then(mm_session::commands::attachment_entry)
                                .is_some(),
                        false,
                    ),
                    entry(
                        "删除",
                        Action::Delete,
                        key(NONE, Key::Backspace),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "删除单个主题",
                        Action::DeleteSingle,
                        key(CMD, Key::Backspace),
                        edit_topic,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "主题上移",
                        Action::MoveUp,
                        key(mods(false, false, true), Key::ArrowUp),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "主题下移",
                        Action::MoveDown,
                        key(mods(false, false, true), Key::ArrowDown),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "主题左移",
                        Action::MoveLeft,
                        key(mods(false, false, true), Key::ArrowLeft),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "主题右移",
                        Action::MoveRight,
                        key(mods(false, false, true), Key::ArrowRight),
                        edit_topic,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "定位中心主题",
                        Action::GoToCentral,
                        key(CMD, Key::R),
                        !self.session.doc().sheets().is_empty(),
                        true,
                    ),
                    entry("查找与替换…", Action::Find, key(CMD, Key::F), true, true),
                ],
            },
            Menu {
                title: "插入",
                items: vec![
                    entry(
                        "子主题",
                        Action::AddChild,
                        key(NONE, Key::Tab),
                        editable,
                        false,
                    ),
                    entry(
                        "同级主题（之后）",
                        Action::AddSibling { before: false },
                        key(NONE, Key::Enter),
                        editable,
                        false,
                    ),
                    entry(
                        "同级主题（之前）",
                        Action::AddSibling { before: true },
                        key(SHIFT, Key::Enter),
                        editable,
                        false,
                    ),
                    entry(
                        "自由主题",
                        Action::AddFloating,
                        None,
                        editable && !self.session.view().outliner,
                        false,
                    ),
                    entry(
                        "专区（拖拽创建）",
                        Action::ZoneTool,
                        None,
                        editable && !self.session.view().outliner,
                        false,
                    ),
                    entry(
                        "上级主题",
                        Action::AddParent,
                        key(CMD, Key::Enter),
                        edit_topic,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "新画布",
                        Action::AddSheet,
                        key(mods(true, false, true), Key::N),
                        editable,
                        true,
                    ),
                ],
            },
            Menu {
                title: "格式",
                items: vec![
                    entry(
                        "加大字体",
                        Action::FontSizeUp,
                        key(CMD | SHIFT, Key::Period),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "减小字体",
                        Action::FontSizeDown,
                        key(CMD | SHIFT, Key::Comma),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry("粗体", Action::Bold, key(CMD, Key::B), edit_topic, false),
                    entry("斜体", Action::Italic, key(CMD, Key::I), edit_topic, false),
                    entry(
                        "下划线",
                        Action::Underline,
                        key(CMD, Key::U),
                        edit_topic,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "更新样式至所有同级主题",
                        Action::UpdateSameLevel,
                        None,
                        edit_topic && self.selection_count() == 1,
                        false,
                    ),
                    entry(
                        "更新样式至所有同类主题",
                        Action::UpdateSameType,
                        key(mods(true, false, true), Key::U),
                        edit_topic && self.selection_count() == 1,
                        false,
                    ),
                    entry(
                        "更新样式至所有细分主题",
                        Action::UpdateSubtopics,
                        None,
                        edit_topic && self.selection_count() == 1,
                        false,
                    ),
                    entry("自由主题居左", Action::AlignLeft, None, can_align, false),
                    entry(
                        "自由主题垂直居中",
                        Action::AlignCenter,
                        None,
                        can_align,
                        false,
                    ),
                    entry("自由主题居右", Action::AlignRight, None, can_align, false),
                    entry("自由主题居上", Action::AlignTop, None, can_align, false),
                    entry(
                        "自由主题水平居中",
                        Action::AlignMiddle,
                        None,
                        can_align,
                        false,
                    ),
                    entry("自由主题居下", Action::AlignBottom, None, can_align, false),
                    entry(
                        "自由主题横向等距分布",
                        Action::DistributeH,
                        None,
                        can_align && self.multiple.len() >= 3,
                        false,
                    ),
                    entry(
                        "自由主题纵向等距分布",
                        Action::DistributeV,
                        None,
                        can_align && self.multiple.len() >= 3,
                        false,
                    ),
                    entry(
                        "重设样式",
                        Action::ResetStyle,
                        key(mods(true, false, true), Key::Num0),
                        edit_topic,
                        false,
                    ),
                ],
            },
            Menu {
                title: "视图",
                items: vec![
                    entry("放大", Action::ZoomIn, key(CMD, Key::Equals), true, true),
                    entry("缩小", Action::ZoomOut, key(CMD, Key::Minus), true, true),
                    entry(
                        "实际大小",
                        Action::ZoomReset,
                        key(CMD, Key::Num0),
                        true,
                        true,
                    ),
                    entry("适应窗口", Action::FitScreen, None, true, true),
                    entry("窗口列表…", Action::WindowList, None, true, false),
                    entry(
                        "缩放窗口（所有标签页）",
                        Action::ZoomWindow,
                        None,
                        true,
                        true,
                    ),
                    entry("前置全部窗口", Action::BringAllFront, None, true, true),
                    entry("最小化", Action::Minimize, key(CMD, Key::M), true, true),
                    entry(
                        "全部最小化",
                        Action::MinimizeAll,
                        key(CMD | Modifiers::ALT, Key::M),
                        true,
                        true,
                    ),
                    entry(
                        "上一个标签页",
                        Action::PrevTab,
                        key(Modifiers::CTRL | SHIFT, Key::Tab),
                        true,
                        false,
                    ),
                    entry(
                        "下一个标签页",
                        Action::NextTab,
                        key(Modifiers::CTRL, Key::Tab),
                        true,
                        false,
                    ),
                    entry(
                        "全屏演说",
                        Action::PitchPresent,
                        key(CMD | Modifiers::ALT, Key::P),
                        self.session.view().zen.is_none() && self.session.view().pitch.is_none(),
                        false,
                    ),
                    entry(
                        "窗口演说",
                        Action::PitchWindowed,
                        None,
                        self.session.view().zen.is_none() && self.session.view().pitch.is_none(),
                        false,
                    ),
                    entry(
                        "专注模式",
                        Action::ToggleZen,
                        key(CMD | Modifiers::ALT, Key::F),
                        !self.session.view().outliner,
                        true,
                    ),
                    entry(
                        "切换全屏",
                        Action::ToggleFullScreen,
                        if cfg!(target_os = "macos") {
                            key(CMD | Modifiers::CTRL, Key::F)
                        } else {
                            key(Modifiers::NONE, Key::F11)
                        },
                        true,
                        true,
                    ),
                    MenuItem::Separator,
                    entry(
                        "折叠或展开",
                        Action::ToggleFold,
                        key(CMD, Key::Slash),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "折叠或展开所有次级分支",
                        Action::ToggleFoldAll,
                        key(mods(true, false, true), Key::Slash),
                        editable,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "切换画布统计",
                        Action::ToggleCounts,
                        None,
                        !self.session.doc().sheets().is_empty(),
                        true,
                    ),
                    entry(
                        "显示或隐藏标签页栏",
                        Action::ToggleTabBar,
                        key(CMD | SHIFT, Key::T),
                        true,
                        true,
                    ),
                    entry("显示或隐藏画布栏", Action::ToggleSheetBar, None, true, true),
                    entry(
                        "显示或隐藏状态栏",
                        Action::ToggleStatusBar,
                        None,
                        true,
                        true,
                    ),
                    entry("笔记导航", Action::ToggleNotes, None, true, true),
                    entry("标记和标签导航", Action::ToggleTags, None, true, true),
                    entry("配色方案", Action::ColorThemePanel, None, true, true),
                    entry("标记面板", Action::MarkerPanel, None, true, true),
                    entry("画布格式", Action::MapPanel, None, true, true),
                    entry("大纲视图", Action::Outliner, None, true, true),
                    entry("导图视图", Action::MindMap, None, true, true),
                    entry(
                        "切换导图与大纲",
                        Action::SwitchRepresentation,
                        key(mods(true, true, false), Key::M),
                        true,
                        true,
                    ),
                    entry("全选主题", Action::SelectAll, key(CMD, Key::A), true, false),
                    entry(
                        "选择全部后代主题",
                        Action::SelectDescendants,
                        None,
                        selected,
                        false,
                    ),
                    entry(
                        "选择并列主题",
                        Action::SelectSiblings,
                        None,
                        selected,
                        false,
                    ),
                    entry("选择同级主题", Action::SelectLevel, None, selected, false),
                    entry("选择自由主题", Action::SelectFloating, None, true, true),
                    entry("选择概要", Action::SelectSummaries, None, true, true),
                    entry("选择联系", Action::SelectRelationships, None, true, true),
                    entry("选择所有图片", Action::SelectImages, None, true, true),
                    entry("选择标注", Action::SelectCallouts, None, true, true),
                    entry(
                        "工具栏仅显示图标",
                        Action::ToolbarStyle(false),
                        None,
                        self.session.toolbar_text(),
                        true,
                    ),
                    entry(
                        "工具栏显示图标和文字",
                        Action::ToolbarStyle(true),
                        None,
                        !self.session.toolbar_text(),
                        true,
                    ),
                    entry(
                        "显示或隐藏添加主题按钮",
                        Action::ToggleAddTopicButton,
                        None,
                        true,
                        true,
                    ),
                    entry(
                        "当前标签页显示或隐藏智能辅助线",
                        Action::ToggleGuideline,
                        None,
                        !self.session.always_guideline(),
                        true,
                    ),
                    entry(
                        "始终显示智能辅助线（开关）",
                        Action::ToggleAlwaysGuideline,
                        None,
                        true,
                        true,
                    ),
                    entry(
                        if self.native_menu {
                            "仅显示该分支 / 显示全部内容"
                        } else if self.session.branch_root(sheet).is_some() {
                            "显示全部内容"
                        } else {
                            "仅显示该分支"
                        },
                        Action::ShowBranchOnly,
                        key(CMD, Key::Semicolon),
                        selected || self.session.branch_root(sheet).is_some(),
                        false,
                    ),
                    entry("画布概览", Action::ToggleOverview, None, true, true),
                    entry("快速入门", Action::ToggleBeginner, None, true, true),
                    entry("主题导航", Action::ToggleOutline, None, true, true),
                    entry(
                        "格式面板",
                        Action::TogglePanel,
                        key(CMD, Key::CloseBracket),
                        true,
                        true,
                    ),
                ],
            },
            Menu {
                title: "画布",
                items: vec![
                    entry(
                        "上一张画布",
                        Action::PreviousSheet,
                        key(CMD | SHIFT, Key::OpenBracket),
                        sheet > 0,
                        true,
                    ),
                    entry(
                        "下一张画布",
                        Action::NextSheet,
                        key(CMD | SHIFT, Key::CloseBracket),
                        sheet + 1 < self.session.doc().sheets().len(),
                        true,
                    ),
                    entry("拷贝当前画布", Action::CopySheet(sheet), None, true, true),
                    entry(
                        "粘贴画布",
                        Action::PasteSheet(sheet),
                        None,
                        editable && self.session.has_copied_sheet(),
                        true,
                    ),
                    entry(
                        "复制当前画布",
                        Action::DuplicateSheet(sheet),
                        None,
                        editable,
                        true,
                    ),
                    entry(
                        "重命名当前画布…",
                        Action::RenameSheet(sheet),
                        None,
                        editable,
                        true,
                    ),
                    entry(
                        "删除当前画布",
                        Action::RemoveSheet(sheet),
                        None,
                        editable && several_sheets,
                        true,
                    ),
                ],
            },
        ]
    }

    /// 带 ⌘/Ctrl/⌥ 的快捷键，修饰键多的排在前面。同一个键只取第一次出现。
    pub(crate) fn modifier_shortcuts(&self) -> Vec<(Shortcut, MenuEntry)> {
        let mut all: Vec<(Shortcut, MenuEntry)> = Vec::new();
        for menu in self.menus() {
            for entry in menu.entries() {
                if let Some(shortcut) = entry.shortcut
                    && (!shortcut.is_plain() || shortcut.key == Key::F11)
                    && !all.iter().any(|(s, _)| *s == shortcut)
                {
                    all.push((shortcut, entry.clone()));
                }
            }
        }
        all.sort_by_key(|(shortcut, _)| std::cmp::Reverse(shortcut.weight()));
        all
    }
}
