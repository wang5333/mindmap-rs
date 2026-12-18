//! 桌面端。
//!
//! 这里只有界面：把布局结果画出来，把鼠标和键盘翻译成引擎的命令。
//! 文档的每一次修改都通过 [`mm_session::Session::run`] 完成，和命令行、Agent 走同一条路，
//! 界面自己不改文档。
//!
//! [`App::ui`] 不依赖真实窗口，测试里用 `egui_kittest` 直接驱动。

mod canvas;
pub mod drag_shortcut_hooks;
mod highlight;
mod measure;
mod menu;
#[cfg(target_os = "macos")]
pub mod native_menu;
mod outliner;
mod overview;
mod panel;
mod pitch;
mod raster;
pub mod relzone_canvas;
mod search;
mod toolbar;
mod zen;
use search::Search;

use eframe::egui;
use mm_format_xmind::Access;
use mm_layout::{Metrics, SheetLayout, layout_branch};
use mm_model::TopicKey;
use mm_session::Session;
use mm_session::commands::Args;
use serde_json::{Value, json};
use std::path::PathBuf;

pub use canvas::View;
pub use menu::{Menu, MenuEntry, MenuItem, Shortcut};

/// 界面上能触发的全部动作。菜单、快捷键和按钮都先变成它，再由 [`App::perform`] 执行。
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    CloseWindow,
    ActivateTab(usize),
    NewTab,
    PrevTab,
    NextTab,
    New,
    Open,
    ClearRecent,
    OpenHome,
    OpenRecent,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    SaveAttachment,
    RemoveAttachment,
    PreviewImage,
    SaveTopicImage,
    ExportPng,
    ExportJpeg,
    ExportSvg,
    ExportMarkdown,
    ExportOpml,
    Undo,
    Redo,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignTop,
    AlignMiddle,
    DistributeV,
    DistributeH,
    AlignBottom,
    AddFloating,
    /// W8：切换专区创建工具（激活后空白拖拽创建专区）。
    ZoneTool,
    AddChild,
    AddSibling {
        before: bool,
    },
    AddParent,
    Delete,
    /// 只删选中的主题，子主题上提一级。
    DeleteSingle,
    Duplicate,
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    ToggleFold,
    ToggleFoldAll,
    FontSizeUp,
    FontSizeDown,
    Bold,
    Italic,
    Underline,
    Cut,
    Copy,
    Paste,
    CopyStyle,
    PasteStyle,
    KeepTextOnly,
    UpdateSameLevel,
    UpdateSameType,
    UpdateSubtopics,
    ResetStyle,
    StartEdit,
    EditRelationship,
    PreviousSheet,
    NextSheet,
    AddSheet,
    CopySheet(usize),
    PasteSheet(usize),
    DuplicateSheet(usize),
    RemoveSheet(usize),
    RenameSheet(usize),
    SwitchSheet(usize),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToolbarStyle(bool),
    ToggleBeginner,
    ToggleAddTopicButton,
    ShowBranchOnly,
    ToggleOverview,
    ToggleGuideline,
    ToggleAlwaysGuideline,
    ToggleTabBar,
    ToggleSheetBar,
    WindowList,
    ZoomWindow,
    Minimize,
    MinimizeAll,
    BringAllFront,
    PitchPresent,
    PitchWindowed,
    ToggleZen,
    ToggleFullScreen,
    ToggleStatusBar,
    ToggleNotes,
    ToggleTags,
    MapPanel,
    ColorThemePanel,
    MarkerPanel,
    Outliner,
    MindMap,
    SwitchRepresentation,
    SelectAll,
    SelectDescendants,
    SelectSiblings,
    SelectLevel,
    SelectFloating,
    SelectSummaries,
    SelectRelationships,
    SelectImages,
    SelectCallouts,
    FitScreen,
    ToggleOutline,
    ToggleCounts,
    /// 收起或展开右侧的格式面板。
    TogglePanel,
    Find,
    GoToCentral,
    Preferences,
    KeyAssist,
    About,
    Quit,
}

/// 正在画布上编辑标题。
struct Editing {
    topic: String,
    text: String,
    /// 刚开始编辑，下一帧要把焦点交给输入框。
    focus: bool,
    /// 刚新建的主题：输入框是空的，什么都没输入就结束时保留默认标题。
    fresh: bool,
    caret: Option<usize>,
    selection: Option<std::ops::Range<usize>>,
}

/// 有未保存的修改时，被拦下来等用户决定的动作。
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    CloseTab,
    New,
    Open(Option<PathBuf>),
    Quit,
}

struct Rename {
    sheet: usize,
    text: String,
    focus: bool,
}

/// 窗口图标的位图，由 `cargo xtask icon` 从 `assets/icon.svg` 生成。
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

/// 窗口和程序坞用的图标。解不开时返回 `None`，窗口照常打开，只是没有图标。
pub fn app_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png).ok()?;
    let rgba = image.to_rgba8();
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// 从启动参数里找要打开的文件。
///
/// 「用本程序打开」和命令行都会把路径放在参数里。老版本 macOS 从访达启动时会带一个
/// `-psn_…` 参数，要跳过；也接受 `file://` 开头的网址形式。
pub fn file_from_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<PathBuf> {
    args.into_iter().skip(1).find_map(|arg| {
        let text = arg.to_string_lossy();
        if text.starts_with("-psn_") || text.is_empty() {
            return None;
        }
        match text.strip_prefix("file://") {
            Some(rest) => Some(PathBuf::from(percent_decode(rest))),
            None if text.starts_with('-') => None,
            None => Some(PathBuf::from(arg)),
        }
    })
}

/// 把网址里的 %XX 还原成字节。坏的转义原样保留。
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match decoded {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 文件对话框。测试里换成不弹窗的实现。
pub trait Dialogs {
    fn reveal(&mut self, _path: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::other("无法显示文件位置"))
    }
    fn open(&mut self) -> Option<PathBuf>;
    fn save(&mut self, suggested: &str, extension: &str) -> Option<PathBuf>;
}

/// 系统自带的文件对话框。
pub struct SystemDialogs;

impl Dialogs for SystemDialogs {
    fn reveal(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(path)
                .status()?;
            if status.success() {
                Ok(())
            } else {
                Err(std::io::Error::other("无法在访达中显示文件"))
            }
        }
        #[cfg(target_os = "windows")]
        {
            let root = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| std::io::Error::other("无法确定系统目录"))?;
            let parent = path.parent().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "路径无父目录")
            })?;
            std::process::Command::new(root.join("explorer.exe"))
                .arg(parent)
                .spawn()
                .map(|_| ())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = path;
            Err(std::io::Error::other("当前系统不支持"))
        }
    }
    fn open(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("导图文件", &["xmind"])
            .pick_file()
    }

    fn save(&mut self, suggested: &str, extension: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(extension, &[extension])
            .set_file_name(suggested)
            .save_file()
    }
}

#[derive(Default)]
struct TabUi {
    sheet: usize,
    selected: Option<String>,
    canvas_focus: Option<TopicKey>,
    multiple: std::collections::HashSet<TopicKey>,
    relationships: Vec<String>,
    outline_range: Option<(String, String)>,
    view: View,
    center_root: bool,
    search: Option<Search>,
    highlight: Option<highlight::Highlight>,
    reveal: Option<String>,
}
pub struct App {
    tabs: Vec<TabUi>,
    session: Session,
    dialogs: Box<dyn Dialogs>,
    sheet: usize,
    view: View,
    selected: Option<String>,
    canvas_focus: Option<TopicKey>,
    multiple: std::collections::HashSet<TopicKey>,
    relationships: Vec<String>,
    // 多选时不设置单选主题，另记起点和当前行，供连续扩选。
    outline_range: Option<(String, String)>,
    summary_drag: Option<(TopicKey, usize, usize)>,
    /// 画布上的概要范围拖动手柄正在拖的状态。
    summary_edge_drag: Option<canvas::SummaryEdgeDrag>,
    relationship_draft: Option<String>,
    editing: Option<Editing>,
    toolbar_reclicked: bool,
    note_draft: Option<(String, String, bool)>,
    layout: Option<SheetLayout>,
    /// 布局是按哪一版文档算的；`None` 表示要重算。
    layout_stamp: Option<(u64, usize, u64)>,
    /// 每次换文档加一，因为不同文档的版本号可能相同。
    epoch: u64,
    frames: u64,
    /// 下一帧把这个主题移到画面中间。
    reveal: Option<String>,
    center_root: bool,
    preview: Option<egui::ColorImage>,
    preview_texture: Option<egui::TextureHandle>,
    show_home: bool,
    recent_query: String,
    recent_grid: bool,
    show_recent: bool,
    show_windows: bool,
    show_preferences: bool,
    key_page: String,
    key_query: String,
    show_keys: bool,
    about: Option<Value>,
    status: Option<String>,
    pending: Option<Pending>,
    rename: Option<Rename>,
    search: Option<Search>,
    highlight: Option<highlight::Highlight>,
    /// 只在文档、画布或版本变化时重新统计隐藏分支。
    counts: Option<((u64, usize, u64), String)>,
    /// 右侧格式面板是否展开。
    /// 菜单由系统顶部菜单栏显示时为真，窗口里就不再画一份。
    maximized: bool,
    pending_maximized: Option<bool>,
    full_screen: bool,
    pending_minimize: bool,
    pending_front: bool,
    pending_full_screen: Option<bool>,
    native_menu: bool,
    /// 上一帧光标是否在输入框里。
    typing: bool,
    blank_click: Option<(u64, usize, egui::Pos2)>,
    drag: Option<canvas::Drag>,
    /// W8：画布上选中的专区 id（点击专区本体/标题），用于显示 resize 手柄。
    zone_selected: Option<String>,
    /// W8：专区创建工具是否激活（激活时空白拖拽创建专区而非平移）。
    zone_tool: bool,
    /// 画布上一帧在窗口里的位置。
    canvas_area: egui::Rect,
    close_window: bool,
    quit: bool,
    /// AI Agent 连进来的通道。
    agent: Option<mm_agent::bridge::Bridge>,
    /// 主题图片的纹理，按文件包里的条目名存。解不出来的记 `None`，不反复重试。
    textures: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// 纹理是给哪一份文档载入的。
    textures_epoch: u64,
}

impl Default for App {
    fn default() -> Self {
        Self::new(Session::blank(), Box::new(SystemDialogs))
    }
}

impl App {
    pub fn new(session: Session, dialogs: Box<dyn Dialogs>) -> Self {
        let zoom = session.zoom();
        Self {
            tabs: Vec::new(),
            session,
            dialogs,
            sheet: 0,
            view: View {
                zoom,
                ..Default::default()
            },
            selected: None,
            multiple: Default::default(),
            relationships: Vec::new(),
            canvas_focus: None,
            outline_range: None,
            summary_drag: None,
            summary_edge_drag: None,
            relationship_draft: None,
            editing: None,
            toolbar_reclicked: false,
            note_draft: None,
            layout: None,
            layout_stamp: None,
            epoch: 0,
            frames: 0,
            reveal: None,
            center_root: true,
            preview: None,
            preview_texture: None,
            show_home: false,
            recent_query: String::new(),
            recent_grid: false,
            show_recent: false,
            show_windows: false,
            show_preferences: false,
            key_page: String::new(),
            key_query: String::new(),
            show_keys: false,
            about: None,
            status: None,
            pending: None,
            rename: None,
            search: None,
            highlight: None,
            counts: None,
            maximized: false,
            pending_maximized: None,
            full_screen: false,
            pending_minimize: false,
            pending_front: false,
            pending_full_screen: None,
            native_menu: false,
            typing: false,
            blank_click: None,
            drag: None,
            zone_selected: None,
            zone_tool: false,
            canvas_area: egui::Rect::NOTHING,
            close_window: false,
            quit: false,
            agent: None,
            textures: Default::default(),
            textures_epoch: 0,
        }
    }

    /// 仅由桌面入口指定偏好路径，测试和独立命令默认只改内存。
    pub fn load_preferences(&mut self, path: PathBuf) {
        if let Err(error) = self.session.load_preferences(path) {
            self.status = Some(format!("读取偏好设置失败：{error}"));
        } else {
            self.view.set_zoom(self.session.zoom(), None);
        }
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    fn select_one(&mut self, id: Option<String>) {
        self.multiple.clear();
        self.summary_drag = None;
        self.summary_edge_drag = None;
        self.relationship_draft = None;
        self.relationships.clear();
        self.canvas_focus = None;
        self.outline_range = None;
        self.toolbar_reclicked = false;
        self.selected = id;
    }
    pub fn selection_count(&self) -> usize {
        if self.multiple.is_empty() {
            usize::from(self.selected.is_some())
        } else {
            self.multiple.len()
        }
    }
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn select(&mut self, id: Option<&str>) {
        self.select_one(id.map(str::to_string));
    }

    pub fn sheet(&self) -> usize {
        self.sheet
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// 格式面板是否展开。
    pub fn panel_open(&self) -> bool {
        self.session.view().format_panel.is_some()
    }

    /// 光标是否在输入框里（编辑标题、查找、重命名）。系统菜单据此让出
    /// 撤销、删除这类键，交给输入框自己处理。
    pub fn is_typing(&self) -> bool {
        self.typing
    }

    /// 外壳已经把菜单挂到系统菜单栏上，窗口里不再画菜单栏。
    pub fn use_native_menu(&mut self, on: bool) {
        self.native_menu = on;
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// 当前导图小地图在窗口中的范围。
    pub fn overview_rect(&self) -> Option<egui::Rect> {
        if self.session.view().zen.is_some()
            || !self.session.view().overview
            || self.session.view().outliner
        {
            return None;
        }
        overview::Overview::new(self.canvas_area, self.layout()?.bounds, self.view).map(|o| o.frame)
    }

    pub fn layout(&self) -> Option<&SheetLayout> {
        self.layout.as_ref()
    }

    /// 主题上一帧画在窗口的什么位置。不在当前画布或被折叠时返回 `None`。
    pub fn topic_screen_rect(&self, id: &str) -> Option<egui::Rect> {
        let key = self.session.doc().find(id)?;
        let node = self
            .layout
            .as_ref()?
            .nodes
            .iter()
            .find(|n| n.topic == key)?;
        Some(self.view.to_screen(self.canvas_area.center(), node.rect))
    }

    /// 选中概要的两个画布拖动手柄（起点、终点）在窗口里的位置。
    /// 不是概要主题、或它的子主题不在布局里时返回 `None`。
    pub fn summary_handle_screen_rects(&self, id: &str) -> Option<(egui::Rect, egui::Rect)> {
        let key = self.session.doc().find(id)?;
        let layout = self.layout.as_ref()?;
        let (_, _, start, end) = self.session.doc().summary_range(key).ok()?;
        let geometry = canvas::summary_geometry(self.session.doc(), layout, key, start, end)?;
        let center = self.canvas_area.center();
        let to =
            |(x, y): (f32, f32)| center + self.view.pan + egui::Vec2::new(x, y) * self.view.zoom;
        let size = egui::Vec2::splat(canvas::SUMMARY_HANDLE_RADIUS * self.view.zoom * 2.0);
        Some((
            egui::Rect::from_center_size(to(geometry.start_point()), size),
            egui::Rect::from_center_size(to(geometry.end_point()), size),
        ))
    }

    /// 窗口标题：文件名，有未保存的修改时前面加圆点。
    pub fn window_title(&self) -> String {
        let name = self
            .session
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名".into());
        let dirty = if self.session.is_dirty() { "● " } else { "" };
        format!("{dirty}{name}")
    }

    /// 界面要求退出时为真。外壳看到后关闭窗口。
    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// 用户点了窗口的关闭按钮。返回 `true` 表示可以直接关。
    pub fn request_quit(&mut self) -> bool {
        self.perform(Action::Quit);
        self.quit
    }

    /// 执行一条引擎命令。失败时把原因显示在状态栏，不弹窗打断。
    fn run(&mut self, id: &str, args: Value) -> Option<Value> {
        let args: Args = match args {
            Value::Object(map) => map,
            _ => Args::new(),
        };
        match self.run_window(id, &args) {
            Ok(value) => {
                self.status = None;
                Some(value)
            }
            Err(error) => {
                self.status = Some(error.to_string());
                None
            }
        }
    }

    /// 窗口和连接到窗口的 Agent 用同一条路径处理依赖当前画布的命令。
    fn run_window(&mut self, id: &str, args: &Args) -> Result<Value, mm_session::CommandError> {
        if self.quit || self.close_window {
            return Err(mm_session::CommandError::BadArgs("窗口正在退出".into()));
        }
        if matches!(id, "pitch.present" | "pitch.presentWindowed") {
            let mut args = args.clone();
            args.entry("sheet").or_insert(json!(self.sheet));
            return self.session.run(id, &args);
        }
        if matches!(id, "rel.editTitle" | "rel.resetPoints") {
            let mut args = args.clone();
            args.entry("sheet").or_insert(json!(self.sheet));
            return self.session.run(id, &args);
        }
        if id == "image.preview" {
            return self.preview_image(args);
        }
        if id == "pref.floatingToolbar" {
            let result = self.session.run(id, args)?;
            self.toolbar_reclicked = false;
            return Ok(result);
        }
        if id == "topic.floatingToolbar" {
            if let Access::ReadOnly(reason) = self.session.access() {
                return Err(mm_session::CommandError::ReadOnly(reason.clone()));
            }
            if self.editing.is_some()
                || self.rename.is_some()
                || self.note_draft.is_some()
                || self.pending.is_some()
            {
                return Err(mm_session::CommandError::BadArgs(
                    "当前有编辑、重命名、笔记草稿或待处理操作，请先完成".into(),
                ));
            }

            let result = self.session.run(id, args)?;

            let topic = result
                .get("topic")
                .and_then(|v| v.as_str())
                .ok_or_else(|| mm_session::CommandError::BadArgs("缺少 topic 字段".into()))?
                .to_owned();

            let action = result
                .get("action")
                .and_then(|v| v.as_str())
                .ok_or_else(|| mm_session::CommandError::BadArgs("缺少 action 字段".into()))?;

            // 切换到结果 sheet 并选中主题
            if let Some(idx) = result.get("sheetIndex").and_then(|v| v.as_u64()) {
                self.switch_sheet(idx as usize);
            }
            if self.selected() != Some(topic.as_str()) || self.selection_count() != 1 {
                self.select_one(Some(topic.clone()));
                self.reveal = Some(topic.clone());
            }

            // 笔记动作：设置草稿
            if action == "note" {
                let text = result
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_owned();
                self.note_draft = Some((topic, text, true));
            }

            return Ok(result);
        }

        if id == "file.closeWindow" {
            return self.close_current(args);
        }
        if matches!(
            id,
            "file.newTab" | "window.nextTab" | "window.prevTab" | "window.list"
        ) {
            if id != "file.newTab" && self.is_typing() {
                return Err(mm_session::CommandError::BadArgs("请先结束输入".into()));
            }
            if self.editing.is_some() || self.rename.is_some() || self.pending.is_some() {
                return Err(mm_session::CommandError::BadArgs(
                    "请先结束编辑或处理对话框".into(),
                ));
            }
            let result = self.change_tab(id, args)?;
            if id == "window.list" {
                self.show_windows = !args.contains_key("activateIndex");
            }
            return Ok(result);
        }
        if id == "view.showBranchOnly" {
            if self.editing.is_some() || self.rename.is_some() {
                return Err(mm_session::CommandError::BadArgs("请先结束编辑".into()));
            }
            let result = self.session.run(id, args)?;
            self.drag = None;
            self.reveal = None;
            if let Some(idx) = result.get("sheetIndex").and_then(|v| v.as_u64()) {
                self.switch_sheet(idx as usize);
            }
            if let Some(t) = result.get("topic").and_then(|v| v.as_str()) {
                self.select_one(Some(t.to_string()));
            } else {
                self.select_one(None);
            }
            self.layout_stamp = None;
            self.center_root = true;
            self.view.pan = egui::Vec2::ZERO;
            return Ok(result);
        }
        if id == "home.openFolder" {
            let result = self.session.run(id, args)?;
            let path = result["path"]
                .as_str()
                .ok_or_else(|| mm_session::CommandError::BadArgs("返回缺少 path 字段".into()))?;
            self.dialogs.reveal(std::path::Path::new(path))?;
            self.show_recent = false;
            return Ok(result);
        }
        if id == "home.search" {
            let result = self.session.run(id, args)?;
            self.show_home = false;
            self.show_recent = true;
            self.recent_query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            return Ok(result);
        }
        if id == "home.recent" {
            let result = self.session.run(id, args)?;
            self.show_home = false;
            self.show_recent = true;
            self.recent_grid = result.get("grid").and_then(Value::as_bool).unwrap_or(false);
            return Ok(result);
        }
        if id == "file.openHome" {
            let result = self.session.run(id, args)?;
            self.show_recent = false;
            self.show_home = true;
            return Ok(result);
        }

        if id == "app.preferences" {
            let result = self.session.run(id, args)?;
            self.show_preferences = true;
            return Ok(result);
        }
        if id == "tools.keyAssist" {
            let result = self.session.run(id, args)?;
            self.show_keys = true;
            self.key_page = result["page"].as_str().unwrap_or("导图").into();
            self.key_query = result["query"].as_str().unwrap_or_default().into();
            return Ok(result);
        }
        if id == "app.about" {
            let result = self.session.run(id, args)?;
            self.about = Some(result.clone());
            return Ok(result);
        }
        if id == "app.quit" {
            let mut value = self.session.run(id, args)?;
            if self.editing.is_some() || self.rename.is_some() || self.pending.is_some() {
                return Err(mm_session::CommandError::BadArgs(
                    "请先结束编辑或处理对话框".into(),
                ));
            }
            self.confirm_quit_from(0);
            value["quitRequested"] = json!(self.quit);
            return Ok(value);
        }
        if id == "window.zoom" {
            self.session.sync_maximized(self.maximized);
            let result = self.session.run(id, args)?;
            self.maximized = self.session.view().maximized;
            self.pending_maximized = Some(self.maximized);
            return Ok(result);
        }
        if id == "window.bringAllFront" {
            let v = self.session.run(id, args)?;
            self.pending_minimize = false;
            self.pending_front = true;
            return Ok(v);
        }

        if matches!(id, "window.minimize" | "window.minimizeAll") {
            let value = self.session.run(id, args)?;
            self.pending_minimize = self.session.view().minimized;
            self.pending_front = false;
            return Ok(value);
        }
        if id == "zen.toggle" {
            self.session.sync_full_screen(self.full_screen);
            let value = self.session.run(id, args)?;
            let new_full = self.session.view().full_screen;
            if new_full != self.full_screen {
                self.pending_full_screen = Some(new_full);
                self.full_screen = new_full;
            }
            return Ok(value);
        }
        if id == "view.fullScreen" {
            self.session.sync_full_screen(self.full_screen);
            let value = self.session.run(id, args)?;
            self.full_screen = self.session.view().full_screen;
            self.pending_full_screen = Some(self.full_screen);
            return Ok(value);
        }

        if id == "view.fitMap" {
            if self.session.view().outliner {
                return Err(mm_session::CommandError::BadArgs(
                    "请先切回导图视图再适应画布".into(),
                ));
            }
            if !args.is_empty() {
                return Err(mm_session::CommandError::BadArgs(
                    "连接窗口时适应当前画布，无须传参".into(),
                ));
            }
            let bounds = self
                .layout
                .as_ref()
                .filter(|_| {
                    self.layout_stamp.is_some_and(|(revision, sheet, _)| {
                        revision == self.session.doc().revision() && sheet == self.sheet
                    })
                })
                .ok_or_else(|| {
                    mm_session::CommandError::BadArgs("画布布局尚未更新，请稍后重试".into())
                })?
                .bounds;
            return self.fit_map(bounds, self.canvas_area);
        }
        if matches!(
            id,
            "view.zoomIn" | "view.zoomOut" | "view.zoomScale" | "view.actualSize" | "doc.stats"
        ) {
            self.session.sync_zoom(self.view.zoom);
            let result = self.session.run(id, args)?;
            if id != "doc.stats"
                && let Some(zoom) = result["zoom"].as_f64()
            {
                self.view.fit_requested = false;
                self.view.set_zoom(zoom as f32, None);
            }
            return Ok(result);
        }
        if matches!(
            id,
            "view.mindMap" | "view.switchMapOutliner" | "view.outliner"
        ) {
            self.session.sync_zoom(self.view.zoom);
            let result = self.session.run(id, args)?;
            if let Some(id) = self.selected.clone() {
                self.center_root = false;
                self.reveal = Some(id);
            }
            return Ok(result);
        }
        if matches!(
            id,
            "outline.moveToEnd" | "edit.moveCaretStart" | "edit.moveCaretEnd"
        ) {
            if id == "outline.moveToEnd" {
                if !self.session.view().outliner
                    || !matches!(self.session.access(), Access::Editable)
                {
                    return Err(mm_session::CommandError::BadArgs(
                        "请打开可编辑的大纲".into(),
                    ));
                }
            } else if self.editing.is_none() {
                return Err(mm_session::CommandError::BadArgs("请先编辑指定标题".into()));
            }
            let mut args = args.clone();
            if let Some(edit) = &self.editing {
                if args.get("topic").and_then(Value::as_str) != Some(&edit.topic) {
                    return Err(mm_session::CommandError::BadArgs(
                        "请先结束当前标题编辑".into(),
                    ));
                }
                if id != "edit.moveCaretStart" {
                    args.insert("draft".into(), json!(edit.text));
                }
            } else if args.contains_key("draft") {
                return Err(mm_session::CommandError::BadArgs(
                    "窗口中请直接编辑标题".into(),
                ));
            }
            let result = self.session.run(id, &args)?;
            if self.editing.is_none()
                && let Some(topic) = result["topic"].as_str()
            {
                if let Some(index) = result["sheetIndex"].as_u64() {
                    self.switch_sheet(index as usize);
                }
                self.start_edit(topic, None);
                self.reveal = Some(topic.into());
            }
            if let Some(edit) = &mut self.editing {
                edit.focus = true;
                edit.caret = result["offset"].as_u64().map(|n| n as usize);
            }
            return Ok(result);
        }
        if id == "edit.lineBreak"
            && let Some(edit) = &mut self.editing
        {
            if args.get("topic").and_then(Value::as_str) != Some(edit.topic.as_str()) {
                return Err(mm_session::CommandError::BadArgs(
                    "请先结束当前标题编辑".into(),
                ));
            }
            let mut args = args.clone();
            args.insert("draft".into(), json!(edit.text));
            if !args.contains_key("start")
                && let Some(range) = &edit.selection
            {
                args.insert("start".into(), json!(range.start));
                args.entry("end").or_insert(json!(range.end));
            }
            let result = self.session.run(id, &args)?;
            if let Some(title) = result["title"].as_str() {
                edit.text = title.into();
                edit.caret = result["offset"].as_u64().map(|n| n as usize);
            }
            return Ok(result);
        }
        if id == "outline.moveToNextSameLevel" {
            if self.editing.is_some() {
                return Err(mm_session::CommandError::BadArgs("请先结束标题编辑".into()));
            }
            let result = self.session.run(id, args)?;
            if let Some(index) = result["sheetIndex"].as_u64() {
                self.switch_sheet(index as usize);
            }
            self.select_one(result["topic"].as_str().map(str::to_owned));
            self.reveal = self.selected.clone();
            self.center_root = false;
            return Ok(result);
        }
        if id == "edit.cut" {
            if self.is_typing()
                || self.editing.is_some()
                || self.rename.is_some()
                || self.note_draft.is_some()
            {
                return Err(mm_session::CommandError::BadArgs("请先结束文本编辑".into()));
            }
            let result = self.session.run(id, args)?;
            if let Some(next) = result["next"].as_str()
                && let Some(key) = self.session.doc().find(next)
                && self.session.doc().sheet_of(key) == Some(self.sheet)
            {
                self.select_one(Some(next.to_owned()));
                self.reveal = self.selected.clone();
            }
            return Ok(result);
        }
        if id.starts_with("select.")
            || matches!(id, "outline.multiSelectUp" | "outline.multiSelectDown")
        {
            if self.editing.is_some()
                || (id == "select.boxSelect" && (self.is_typing() || self.rename.is_some()))
            {
                return Err(mm_session::CommandError::BadArgs("请先结束文本编辑".into()));
            }
            let mut args = args.clone();
            if matches!(
                id,
                "select.all"
                    | "select.floating"
                    | "select.summaries"
                    | "select.relationships"
                    | "select.images"
                    | "select.callouts"
                    | "select.boxSelect"
            ) {
                args.entry("sheet").or_insert(json!(self.sheet));
            }
            let directional = matches!(id, "select.navigate" | "select.extend");
            let result = if directional || id == "select.boxSelect" {
                if directional && !args.contains_key("topic") && !args.contains_key("sheet") {
                    self.direction_origin(id, &mut args);
                }
                if let Some(layout) = self.layout.as_ref().filter(|_| {
                    self.layout_stamp.is_some_and(|(revision, sheet, _)| {
                        revision == self.session.doc().revision() && sheet == self.sheet
                    })
                }) {
                    mm_session::commands::navigate_with_layout(&self.session, id, &args, layout)?
                } else {
                    self.session.run(id, &args)?
                }
            } else {
                self.session.run(id, &args)?
            };
            if let Some(page) = result["sheetIndex"].as_u64() {
                self.switch_sheet(page as usize);
            }
            let ids = result["topics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str);
            self.select_one(None);
            self.multiple = ids.filter_map(|id| self.session.doc().find(id)).collect();
            if id == "select.relationships" {
                self.relationships = result["relationships"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
            }
            if self.multiple.len() == 1
                && let Some(&key) = self.multiple.iter().next()
            {
                self.select_one(self.id_of(key));
            }
            if directional {
                self.reveal = result["focus"].as_str().map(str::to_owned);
                self.canvas_focus = self
                    .reveal
                    .as_deref()
                    .and_then(|id| self.session.doc().find(id));
                self.center_root = false;
            } else if let (Some(topic), Some(focus)) = (
                args.get("topic").and_then(Value::as_str),
                result["focus"].as_str(),
            ) {
                self.outline_range = Some((topic.to_owned(), focus.to_owned()));
                self.reveal = Some(focus.to_owned());
            }
            return Ok(result);
        }
        if matches!(id, "edit.undo" | "edit.redo") {
            let active = self
                .session
                .doc()
                .sheets()
                .get(self.sheet)
                .map(|s| s.id.clone());
            let result = self.session.run(id, args)?;
            // 复制发生在中间时，撤销后同序号已是另一张画布。优先跟随原画布，
            // 副本被撤销时回到它的左邻（源画布）。
            if let Some(active) = active {
                let next = self
                    .session
                    .doc()
                    .sheets()
                    .iter()
                    .position(|s| s.id == active)
                    .unwrap_or_else(|| self.sheet.saturating_sub(1));
                self.switch_sheet(next);
            }
            self.after_history();
            return Ok(result);
        }
        if !matches!(
            id,
            "edit.goToCentral"
                | "topic.addFloating"
                | "sheet.copy"
                | "sheet.paste"
                | "sheet.duplicate"
                | "sheet.prev"
                | "sheet.next"
                | "map.topicCount"
                | "label.highlight"
                | "marker.highlight"
        ) {
            let layout = self.layout.as_ref().filter(|_| {
                self.layout_stamp.is_some_and(|(revision, sheet, _)| {
                    revision == self.session.doc().revision() && sheet == self.sheet
                })
            });
            if matches!(id, "structure.unbalancedRightCount" | "map.balance")
                && !args.contains_key("sheet")
            {
                let mut current = args.clone();
                current.insert("sheet".into(), json!(self.sheet));
                return self.session.run_with_layout(id, &current, layout);
            }
            return self.session.run_with_layout(id, args, layout);
        }
        if self.editing.is_some() {
            return Err(mm_session::CommandError::BadArgs("请先结束标题编辑".into()));
        }
        let mut args = args.clone();
        args.entry("sheet").or_insert_with(|| json!(self.sheet));
        let result = self.session.run(id, &args)?;
        // 右键复制相邻画布时，新画布的序号可能恰好等于当前序号。先定位源，
        // 让 switch_sheet 一定能清空旧选区和高亮。
        if matches!(id, "sheet.duplicate" | "sheet.paste")
            && let Some(source) = result["sourceIndex"].as_u64()
        {
            self.sheet = source as usize;
        }
        if let Some(index) = result["sheetIndex"].as_u64() {
            self.switch_sheet(index as usize);
        }
        if id == "label.highlight" {
            self.set_highlight("label.highlight", &result);
        } else if id == "marker.highlight" {
            self.set_highlight("marker.highlight", &result);
        }
        if id == "map.topicCount" {
            self.cache_counts(&result);
        }
        if id == "edit.goToCentral" {
            self.select_one(result["rootTopic"].as_str().map(str::to_owned));
            self.view.fit_requested = false;
            self.reveal = None;
            self.center_root = true;
        }
        Ok(result)
    }

    fn multiple_ids(&self) -> Vec<String> {
        // 多选集合没有顺序，按文档顺序收集并把上次焦点放到末尾。
        let doc = self.session.doc();
        let mut ids = Vec::with_capacity(self.multiple.len());
        let mut focus = None;
        if let Some(page) = doc.sheets().get(self.sheet) {
            for key in doc.walk(page.root).filter(|k| self.multiple.contains(k)) {
                if Some(key) == self.canvas_focus {
                    focus = self.id_of(key);
                } else if let Some(id) = self.id_of(key) {
                    ids.push(id);
                }
            }
        }
        ids.extend(focus);
        ids
    }

    fn direction_origin(&self, id: &str, args: &mut Args) {
        if id == "select.extend" && !self.multiple.is_empty() {
            let ids = self.multiple_ids();
            if ids.is_empty() {
                args.insert("sheet".into(), json!(self.sheet));
            } else {
                args.insert("topic".into(), json!(ids));
            }
        } else if let Some(topic) = self.selected_id() {
            args.insert("topic".into(), json!(topic));
        } else {
            args.insert("sheet".into(), json!(self.sheet));
        }
    }

    fn selected_key(&self) -> Option<TopicKey> {
        let key = self.session.doc().find(self.selected.as_deref()?)?;
        self.session.doc().is_live(key).then_some(key)
    }

    /// 选中且仍然存在的主题 ID。
    fn selected_id(&self) -> Option<String> {
        self.selected_key().and_then(|key| self.id_of(key))
    }

    fn id_of(&self, key: TopicKey) -> Option<String> {
        self.session.doc().topic(key).map(|t| t.id.clone())
    }

    fn root_id(&self) -> Option<String> {
        let root = self.session.doc().sheets().get(self.sheet)?.root;
        self.id_of(self.session.branch_root(self.sheet).unwrap_or(root))
    }

    fn is_root(&self, key: TopicKey) -> bool {
        self.session
            .doc()
            .sheets()
            .iter()
            .any(|sheet| sheet.root == key)
    }

    /// 换了文档之后，界面状态回到初始。
    fn document_replaced(&mut self) {
        self.preview = None;
        self.preview_texture = None;
        self.layout_stamp = None;
        self.epoch += 1;
        self.sheet = 0;
        self.select_one(None);
        self.editing = None;
        self.search = None;
        self.rename = None;
        self.center_root = true;
        self.view = View {
            zoom: self.session.zoom(),
            ..Default::default()
        };
    }

    fn start_edit(&mut self, id: &str, replace_with: Option<&str>) {
        let Some(key) = self.session.doc().find(id) else {
            return;
        };
        if let Access::ReadOnly(reason) = self.session.access() {
            self.status = Some(format!("文件只读：{reason}"));
            return;
        }
        let current = self
            .session
            .doc()
            .topic(key)
            .map(|t| t.title_str().to_string())
            .unwrap_or_default();
        self.select_one(Some(id.to_string()));
        self.editing = Some(Editing {
            topic: id.to_string(),
            text: replace_with.map_or(current, str::to_string),
            focus: true,
            fresh: false,
            caret: None,
            selection: None,
        });
    }

    /// 结束标题编辑。标题没变就不产生撤销步骤。
    fn commit_edit(&mut self) {
        let Some(edit) = self.editing.take() else {
            return;
        };
        let unchanged = self
            .session
            .doc()
            .find(&edit.topic)
            .and_then(|key| self.session.doc().topic(key))
            .is_none_or(|topic| topic.title_str() == edit.text);
        if !unchanged && !(edit.fresh && edit.text.is_empty()) {
            self.run(
                "topic.setTitle",
                json!({ "topic": edit.topic, "title": edit.text }),
            );
        }
    }

    fn cancel_edit(&mut self) {
        self.editing = None;
    }

    pub fn perform(&mut self, action: Action) {
        if self.relationship_draft.is_some() {
            return;
        }
        if self.pending.is_some() || self.note_draft.is_some() || self.quit || self.close_window {
            return;
        }
        if matches!(
            action,
            Action::PrevTab
                | Action::NextTab
                | Action::Cut
                | Action::Copy
                | Action::Paste
                | Action::AlignLeft
                | Action::AlignCenter
                | Action::AlignRight
                | Action::AlignTop
                | Action::AlignMiddle
                | Action::DistributeV
                | Action::DistributeH
                | Action::AlignBottom
                | Action::KeepTextOnly
        ) && (self.editing.is_some() || self.rename.is_some() || self.is_typing())
        {
            return;
        }
        if !matches!(action, Action::StartEdit) {
            self.commit_edit();
        }
        match action {
            Action::PrevTab => {
                self.run("window.prevTab", json!({}));
            }
            Action::NextTab => {
                self.run("window.nextTab", json!({}));
            }
            Action::NewTab => {
                self.run("file.newTab", json!({}));
            }
            Action::ActivateTab(index) => {
                self.run("file.newTab", json!({"activateIndex":index}));
            }
            Action::CloseWindow => {
                self.run("file.closeWindow", json!({}));
            }
            Action::New => self.guarded(Pending::New),
            Action::ClearRecent => {
                self.run("file.clearRecent", json!({}));
            }
            Action::OpenHome => {
                self.run("file.openHome", json!({}));
            }
            Action::OpenRecent => {
                self.recent_query.clear();
                self.run("home.recent", json!({}));
            }
            Action::Open => self.guarded(Pending::Open(None)),
            Action::OpenPath(path) => self.guarded(Pending::Open(Some(path))),
            Action::Save => {
                self.save();
            }
            Action::SaveAs => {
                self.save_as();
            }
            Action::SaveAttachment => self.export_resource(
                "export.saveAttachment",
                "附件",
                mm_session::commands::attachment_entry,
            ),
            Action::PreviewImage => {
                if let Some(topic) = self.selected_id() {
                    self.run("image.preview", json!({"topic":topic}));
                }
            }
            Action::SaveTopicImage => self.export_resource(
                "export.saveTopicImage",
                "图片",
                mm_session::commands::topic_image_entry,
            ),
            Action::ExportPng => self.export("导图.png", "png", "export.png"),
            Action::ExportJpeg => self.export("导图.jpeg", "jpeg", "export.jpeg"),
            Action::ExportSvg => self.export("导图.svg", "svg", "file.export.svg"),
            Action::ExportMarkdown => self.export("导图.md", "md", "export.markdown"),
            Action::ExportOpml => self.export("导图.opml", "opml", "export.opml"),
            Action::Undo => {
                self.run("edit.undo", json!({}));
            }
            Action::Redo => {
                self.run("edit.redo", json!({}));
            }
            Action::AddFloating => {
                if !self.session.view().outliner {
                    self.add_floating(self.floating_menu_point());
                }
            }
            Action::ZoneTool => {
                self.zone_tool = !self.zone_tool;
                self.status = Some(if self.zone_tool {
                    "专区创建：在空白处拖出矩形".to_string()
                } else {
                    "已退出专区创建".to_string()
                });
            }
            Action::AddChild => self.add_child(),
            Action::AddSibling { before } => self.add_sibling(before),
            Action::AddParent => {
                if let Some(id) = self.selected_id()
                    && let Some(result) = self.run("topic.addParent", json!({ "topic": id }))
                {
                    self.edit_new(&result);
                }
            }
            Action::RemoveAttachment => {
                self.run("attachment.remove", json!({"topic":self.selected}));
            }
            Action::Delete => self.delete_selected(),
            Action::DeleteSingle => {
                if let Some(id) = self.selected_id()
                    && self
                        .run("edit.deleteSingleTopic", json!({ "topic": id }))
                        .is_some()
                {
                    self.select_one(None);
                }
            }
            Action::Duplicate => {
                if let Some(id) = self.selected_id()
                    && let Some(result) = self.run("edit.duplicate", json!({ "topic": id }))
                    && let Some(new_id) = result.get("id").and_then(Value::as_str)
                {
                    self.reveal = Some(new_id.to_string());
                    self.select_one(Some(new_id.to_string()));
                }
            }
            Action::ToggleFold => {
                if let Some(id) = self.selected.clone() {
                    self.run("topic.setFolded", json!({ "topic": id }));
                }
            }
            Action::ToggleFoldAll => {
                let args = match self.selected_id() {
                    Some(id) => json!({ "topic": id }),
                    None => json!({ "sheet": self.sheet }),
                };
                self.run("view.toggleFoldAll", args);
            }
            Action::Cut | Action::Copy => {
                let args = if !self.multiple.is_empty() {
                    json!({"topic":self.multiple_ids()})
                } else if let Some(id) = self.selected_id() {
                    json!({"topic":id})
                } else {
                    return;
                };
                if matches!(action, Action::Cut) {
                    self.run("edit.cut", args);
                } else {
                    self.run("edit.copy", args);
                }
            }
            Action::Paste => {
                if let Some(id) = self.selected_id()
                    && let Some(result) = self.run("edit.paste", json!({"topic":id}))
                    && let Some(ids) = result["ids"].as_array()
                {
                    let first = ids.first().and_then(Value::as_str).map(str::to_owned);
                    self.reveal = first.clone();
                    if ids.len() == 1 {
                        self.select_one(first);
                    } else {
                        self.select_one(None);
                        self.multiple = ids
                            .iter()
                            .filter_map(|id| self.session.doc().find(id.as_str()?))
                            .collect();
                    }
                }
            }
            Action::AlignCenter
            | Action::AlignLeft
            | Action::PasteStyle
            | Action::AlignRight
            | Action::AlignTop
            | Action::AlignMiddle
            | Action::DistributeV
            | Action::DistributeH
            | Action::AlignBottom
            | Action::FontSizeUp
            | Action::FontSizeDown
            | Action::KeepTextOnly => {
                if let Some(command) = action.command() {
                    if !self.multiple.is_empty() {
                        self.run(command, json!({"topic":self.multiple_ids()}));
                    } else if let Some(id) = self.selected_id() {
                        self.run(command, json!({"topic":id}));
                    }
                }
            }
            Action::MoveUp
            | Action::MoveDown
            | Action::MoveLeft
            | Action::MoveRight
            | Action::Bold
            | Action::Italic
            | Action::Underline
            | Action::CopyStyle
            | Action::UpdateSameLevel
            | Action::UpdateSameType
            | Action::UpdateSubtopics
            | Action::ResetStyle => {
                if let Some(id) = self.selected_id()
                    && let Some(command) = action.command()
                {
                    self.run(command, json!({ "topic": id }));
                }
            }
            Action::EditRelationship => self.begin_relationship_edit(),
            Action::StartEdit => {
                if self.relationships.len() == 1 {
                    self.begin_relationship_edit();
                    return;
                }
                if self.editing.is_none()
                    && let Some(id) = self.selected.clone()
                {
                    self.start_edit(&id, None);
                }
            }
            Action::PreviousSheet => {
                self.run("sheet.prev", json!({}));
            }
            Action::NextSheet => {
                self.run("sheet.next", json!({}));
            }
            Action::AddSheet => {
                if self.run("sheet.add", json!({})).is_some() {
                    self.switch_sheet(self.session.doc().sheets().len().saturating_sub(1));
                }
            }
            Action::CopySheet(index) => {
                if let Some(result) = self.run("sheet.copy", json!({"sheet":index})) {
                    self.status = Some(format!("已拷贝画布，共 {} 个主题", result["count"]));
                }
            }
            Action::PasteSheet(index) => {
                self.run("sheet.paste", json!({"sheet":index}));
            }
            Action::DuplicateSheet(index) => {
                self.run("sheet.duplicate", json!({"sheet":index}));
            }
            Action::RemoveSheet(index) => {
                if self
                    .run("sheet.remove", json!({ "sheet": index }))
                    .is_some()
                {
                    let last = self.session.doc().sheets().len().saturating_sub(1);
                    self.switch_sheet(self.sheet.min(last));
                }
            }
            Action::RenameSheet(index) => {
                if let Some(sheet) = self.session.doc().sheets().get(index) {
                    self.rename = Some(Rename {
                        sheet: index,
                        text: sheet.title.clone().unwrap_or_default(),
                        focus: true,
                    });
                }
            }
            Action::SwitchSheet(index) => self.switch_sheet(index),
            Action::ZoomIn => {
                self.run("view.zoomIn", json!({}));
            }
            Action::ZoomOut => {
                self.run("view.zoomOut", json!({}));
            }
            Action::ZoomReset => {
                self.run("view.actualSize", json!({}));
            }
            Action::ToolbarStyle(text) => {
                self.run(
                    "view.toolbarStyle",
                    json!({"style": if text { "iconsAndText" } else { "icons" }}),
                );
            }
            Action::ToggleAddTopicButton => {
                self.run("pref.addTopicButton", json!({}));
            }
            Action::ToggleAlwaysGuideline => {
                if self.run("pref.guideline", json!({})).is_some() {
                    self.status = Some(if self.session.always_guideline() {
                        "拖动主题时始终显示智能辅助线".into()
                    } else {
                        "智能辅助线已恢复各标签页的设置".into()
                    });
                }
            }
            Action::ToggleGuideline => {
                self.run("topic.smartGuideline", json!({}));
            }
            Action::ShowBranchOnly => {
                if self.session.branch_root(self.sheet).is_some() {
                    self.run("view.showBranchOnly", json!({}));
                } else if let Some(t) = self.selected_id() {
                    self.run("view.showBranchOnly", json!({"topic":t}));
                }
            }
            Action::ToggleOverview => {
                self.run("map.overview", json!({}));
            }
            Action::ToggleBeginner => {
                self.run("view.beginnerMode", json!({}));
            }
            Action::ToggleTabBar => {
                self.run("view.tabBar", json!({}));
            }
            Action::ToggleSheetBar => {
                self.run("view.sheetBar", json!({}));
            }
            Action::WindowList => {
                self.run("window.list", json!({}));
            }
            Action::ZoomWindow => {
                self.run("window.zoom", json!({}));
            }
            Action::BringAllFront => {
                self.run("window.bringAllFront", json!({}));
            }
            Action::MinimizeAll => {
                self.run("window.minimizeAll", json!({}));
            }
            Action::Minimize => {
                self.run("window.minimize", json!({}));
            }
            Action::PitchPresent => {
                self.run("pitch.present", json!({}));
            }
            Action::PitchWindowed => {
                self.run("pitch.presentWindowed", json!({}));
            }
            Action::ToggleZen => {
                self.run("zen.toggle", json!({}));
            }
            Action::ToggleFullScreen => {
                self.run("view.fullScreen", json!({}));
            }
            Action::ToggleStatusBar => {
                self.run("view.statusBar", json!({}));
            }
            Action::ToggleNotes => {
                self.run("view.navPanel.notes", json!({}));
            }
            Action::ToggleTags => {
                self.run("view.navPanel.markers", json!({}));
            }
            Action::ColorThemePanel => {
                self.run("view.formatPanel.colorTheme", json!({}));
            }
            Action::MarkerPanel => {
                self.run("view.markerPanel", json!({}));
            }
            Action::MapPanel => {
                self.run("view.formatPanel.map", json!({}));
            }
            Action::Outliner => {
                self.run("view.outliner", json!({}));
            }
            Action::MindMap => {
                self.run("view.mindMap", json!({}));
            }
            Action::SwitchRepresentation => {
                self.run("view.switchMapOutliner", json!({}));
            }
            Action::SelectAll => {
                self.run("select.all", json!({}));
            }
            Action::SelectDescendants => {
                if let Some(id) = self.selected.clone() {
                    self.run("select.descendants", json!({"topic":id}));
                }
            }
            Action::SelectSiblings => {
                if let Some(id) = self.selected.clone() {
                    self.run("select.siblings", json!({"topic":id}));
                }
            }
            Action::SelectLevel => {
                if let Some(id) = self.selected.clone() {
                    self.run("select.sameLevel", json!({"topic":id}));
                }
            }
            Action::SelectFloating => {
                self.run("select.floating", json!({}));
            }
            Action::SelectRelationships => {
                self.run("select.relationships", json!({}));
            }
            Action::SelectSummaries => {
                self.run("select.summaries", json!({}));
            }
            Action::SelectImages => {
                self.run("select.images", json!({}));
            }
            Action::SelectCallouts => {
                self.run("select.callouts", json!({}));
            }
            Action::FitScreen => {
                if self.session.view().outliner {
                    self.status = Some("请先切回导图视图再适应画布".into());
                } else {
                    self.view.fit_requested = true;
                }
            }
            Action::ToggleCounts => {
                self.run("map.topicCount", json!({"enabled": self.counts.is_none()}));
            }
            Action::ToggleOutline => {
                self.run("view.navPanel.topic", json!({}));
            }
            Action::TogglePanel => {
                self.run("view.formatPanel.style", json!({}));
            }
            Action::GoToCentral => {
                self.run("edit.goToCentral", json!({}));
            }
            Action::Find => {
                self.search.get_or_insert_default().focus = true;
            }
            Action::Preferences => {
                self.run("app.preferences", json!({}));
            }
            Action::KeyAssist => {
                self.run("tools.keyAssist", json!({}));
            }
            Action::About => {
                self.run("app.about", json!({}));
            }
            Action::Quit => {
                self.run("app.quit", json!({}));
            }
        }
    }

    /// 撤销或重做之后，选中的主题可能已经不在了。
    fn after_history(&mut self) {
        if self.selected.is_some() && self.selected_key().is_none() {
            self.select_one(None);
        }
        let sheets = self.session.doc().sheets().len();
        if self.sheet >= sheets {
            self.sheet = sheets.saturating_sub(1);
            self.center_root = true;
        }
    }

    fn switch_sheet(&mut self, index: usize) {
        if index < self.session.doc().sheets().len() && index != self.sheet {
            self.blank_click = None;
            self.drag = None;
            self.sheet = index;
            self.highlight = None;
            self.select_one(None);
            self.center_root = true;
            self.view = View::default();
        }
    }

    fn add_floating(&mut self, at: egui::Pos2) {
        let point = (at - self.canvas_area.center() - self.view.pan) / self.view.zoom;
        let result = self.run(
            "topic.addFloating",
            json!({"sheet":self.sheet,"x":point.x,"y":point.y}),
        );
        if let Some(value) = result {
            self.edit_new(&value);
        }
    }

    fn floating_menu_point(&self) -> egui::Pos2 {
        let center = self.canvas_area.center();
        let layout = match self.layout.as_ref() {
            Some(l) => l,
            None => return center,
        };
        let offset = 120.0 * self.view.zoom;
        let max_attempts = 48usize;
        for attempt in 0..max_attempts {
            let angle = (attempt as f32) * std::f32::consts::FRAC_PI_4;
            let radius = offset * (1 + attempt / 8) as f32;
            let candidate = egui::pos2(
                center.x + angle.cos() * radius,
                center.y + angle.sin() * radius,
            );
            let target =
                egui::Rect::from_center_size(candidate, egui::vec2(120., 60.) * self.view.zoom);
            if !self.canvas_area.contains_rect(target) {
                continue;
            }
            if !layout
                .nodes
                .iter()
                .any(|node| self.view.to_screen(center, node.rect).intersects(target))
            {
                return candidate;
            }
        }
        self.view.to_screen(center, layout.bounds).right_center() + egui::vec2(offset, 0.)
    }

    fn add_child(&mut self) {
        let Some(parent) = self.selected.clone().or_else(|| self.root_id()) else {
            return;
        };
        // 父主题折叠着的话先展开，否则新主题看不见。
        let folded = self
            .session
            .doc()
            .find(&parent)
            .and_then(|key| self.session.doc().topic(key))
            .is_some_and(|topic| topic.folded);
        if folded {
            self.run(
                "topic.setFolded",
                json!({ "topic": parent, "folded": false }),
            );
        }
        if let Some(result) = self.run("topic.addChild", json!({ "parent": parent })) {
            self.edit_new(&result);
        }
    }

    fn add_sibling(&mut self, before: bool) {
        if self.session.view().outliner && !before {
            if let Some(id) = self.selected.clone().or_else(|| self.root_id())
                && let Some(result) = self.run("outline.createTopic", json!({"topic":id}))
            {
                self.edit_new(&result);
            }
            return;
        }
        let Some(key) = self.selected_key() else {
            return self.add_child();
        };
        // 中心主题没有同级，按原版的习惯改为加子主题。
        if self.is_root(key) {
            return self.add_child();
        }
        let Some(id) = self.id_of(key) else { return };
        if let Some(result) = self.run("topic.addSibling", json!({ "topic": id, "before": before }))
        {
            self.edit_new(&result);
        }
    }

    fn edit_new(&mut self, result: &Value) {
        if let Some(id) = result.get("id").and_then(Value::as_str) {
            let id = id.to_string();
            self.reveal = Some(id.clone());
            // 新主题带着默认标题。输入框从空开始，打字就是替换，和原版直接打字的效果一样。
            self.start_edit(&id, Some(""));
            if let Some(edit) = self.editing.as_mut() {
                edit.fresh = true;
            }
        }
    }

    fn delete_selected(&mut self) {
        let Some(key) = self.selected_key() else {
            return;
        };
        let Some(id) = self.id_of(key) else { return };
        if self.session.view().outliner {
            if let Some(result) = self.run("outline.quickDelete", json!({"topic":id})) {
                self.select_one(result["next"].as_str().map(str::to_owned));
                self.reveal = self.selected.clone();
            }
            return;
        }
        // 删除后选中相邻的主题，方便连续操作。
        let doc = self.session.doc();
        let next = doc.topic(key).and_then(|topic| {
            let parent = topic.parent()?;
            let siblings = doc.topic(parent)?.children();
            let at = siblings.iter().position(|k| *k == key)?;
            let neighbour = siblings
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|i| siblings.get(i)))
                .copied()
                .unwrap_or(parent);
            doc.topic(neighbour).map(|t| t.id.clone())
        });
        if self.run("topic.delete", json!({ "topic": id })).is_some() {
            self.select_one(next);
        }
    }

    /// 会丢掉当前文档的动作：有未保存的修改时先问。
    fn guarded(&mut self, pending: Pending) {
        if self.session.is_dirty() {
            self.pending = Some(pending);
        } else {
            self.proceed(pending);
        }
    }

    fn proceed(&mut self, pending: Pending) {
        match pending {
            Pending::New => {
                if self
                    .run("file.new", json!({ "discardChanges": true }))
                    .is_some()
                {
                    self.document_replaced();
                }
            }
            Pending::Open(path) => {
                let Some(path) = path.or_else(|| self.dialogs.open()) else {
                    return;
                };
                let opened = self.run(
                    "file.open",
                    json!({ "path": path.display().to_string(), "discardChanges": true }),
                );
                if opened.is_some() {
                    self.document_replaced();
                    if let Access::ReadOnly(reason) = self.session.access() {
                        self.status = Some(format!("文件只读：{reason}"));
                    }
                }
            }
            Pending::CloseTab => {
                let old = self.session.tab_index();
                if self.session.confirm_close_tab() {
                    self.after_close(old);
                } else {
                    self.close_window = true;
                }
            }
            Pending::Quit => self.confirm_quit_from(self.session.tab_index() + 1),
        }
    }

    /// 保存。返回是否成功。
    fn save(&mut self) -> bool {
        if self.session.path().is_none() {
            return self.save_as();
        }
        let saved = self.run("file.save", json!({})).is_some();
        if saved {
            self.status = Some("已保存".into());
        }
        saved
    }

    fn save_as(&mut self) -> bool {
        let suggested = self
            .session
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名.xmind".into());
        let Some(mut path) = self.dialogs.save(&suggested, "xmind") else {
            return false;
        };
        if path.extension().is_none() {
            path.set_extension("xmind");
        }
        // 系统的保存对话框已经问过是否覆盖。
        let saved = self
            .run(
                "file.saveAs",
                json!({ "path": path.display().to_string(), "overwrite": true }),
            )
            .is_some();
        if saved {
            self.status = Some(format!("已保存到 {}", path.display()));
        }
        saved
    }

    fn selected_topic(&self) -> Option<&mm_model::Topic> {
        self.session.doc().topic(self.selected_key()?)
    }

    fn export_resource(
        &mut self,
        command: &str,
        kind: &str,
        entry: fn(&mm_model::Topic) -> Option<&str>,
    ) {
        let Some(name) = self.selected_topic().and_then(entry) else {
            self.status = Some(format!("请先选择带包内{kind}的主题"));
            return;
        };
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .filter(|ext| {
                !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .unwrap_or("bin")
            .to_owned();
        let Some(path) = self.dialogs.save(&format!("{kind}.{ext}"), &ext) else {
            return;
        };
        if self
            .run(
                command,
                json!({"topic":self.selected,"path":path.display().to_string(),"overwrite":true}),
            )
            .is_some()
        {
            self.status = Some(format!("已另存到 {}", path.display()));
        }
    }

    fn export(&mut self, suggested: &str, extension: &str, command: &str) {
        let Some(path) = self.dialogs.save(suggested, extension) else {
            return;
        };
        let done = self.run(
            command,
            json!({ "path": path.display().to_string(), "sheet": self.sheet, "overwrite": true }),
        );
        if let Some(result) = done {
            let mut message = format!("已导出到 {}", path.display());
            if result["skippedTopics"].as_u64().unwrap_or(0) > 0
                || result["skippedImages"].as_u64().unwrap_or(0) > 0
                || result["skippedRelationships"].as_u64().unwrap_or(0) > 0
                || !result["unsupportedStructure"].is_null()
            {
                message.push_str("（部分主题、图片、联系线或结构无法完整绘制）");
            }
            self.status = Some(message);
        }
    }

    fn refresh_layout(&mut self, ctx: &egui::Context) {
        // 系统字体是按需在后台加载的，头几帧量出来的宽度可能还不准，所以多算几次。
        let warmup = self.frames.min(8);
        let stamp = (
            self.session.doc().revision(),
            self.sheet,
            self.epoch + warmup * 1_000_003,
        );
        if self.layout_stamp == Some(stamp) && self.layout.is_some() {
            return;
        }
        let measurer = measure::EguiMeasurer::new(ctx);
        self.layout = layout_branch(
            self.session.doc(),
            self.sheet,
            self.session.branch_root(self.sheet),
            &measurer,
            &Metrics::default(),
        );
        self.layout_stamp = Some(stamp);
    }

    /// 画出整个界面并处理输入。每帧调用一次。
    /// 让 AI Agent 能通过这个通道控制窗口。
    pub fn attach_agent(&mut self, bridge: mm_agent::bridge::Bridge) {
        self.agent = Some(bridge);
    }

    /// 执行 Agent 发来的命令。和菜单、快捷键走的是同一个引擎，能撤销。
    pub fn run_for_agent(&mut self, id: &str, args: &Args) -> Result<Value, mm_agent::Failure> {
        if self.pending.is_some() {
            return Err(
                mm_session::CommandError::BadArgs("请等待用户处理未保存修改".into()).into(),
            );
        }
        if self.relationship_draft.is_some() {
            return Err(mm_session::CommandError::BadArgs("请先结束联系编辑".into()).into());
        }
        if self.note_draft.is_some()
            && mm_session::commands::find(id).is_none_or(|c| c.effect != mm_session::Effect::Query)
        {
            return Err(mm_session::CommandError::BadArgs("请先结束笔记编辑".into()).into());
        }
        use mm_session::Effect;
        if (self.editing.is_some() || self.rename.is_some())
            && mm_session::commands::find(id)
                .is_some_and(|c| matches!(c.effect, Effect::Edit | Effect::History | Effect::File))
        {
            return Err(
                mm_session::CommandError::BadArgs("请等待用户结束编辑或重命名".into()).into(),
            );
        }
        self.session.set_agent_origin(true);
        let run_res = self.run_window(id, args);
        self.session.set_agent_origin(false);
        let result = run_res?;
        if id == "home.recent" {
            self.recent_query.clear();
        }
        if matches!(id, "file.new" | "file.open") {
            self.document_replaced();
        }
        self.status = Some(format!("AI Agent 执行了：{id}"));
        Ok(result)
    }

    fn serve_agent(&mut self) {
        while let Some(request) = self.agent.as_ref().and_then(|bridge| bridge.try_next()) {
            let result = self.run_for_agent(&request.id, &request.args);
            request.respond(result);
        }
    }

    /// 系统可自行进出全屏。保留本帧尚未发出的请求。
    pub fn observe_full_screen(&mut self, ctx: &egui::Context) {
        self.observe_zoom(ctx);
        let reported = ctx.input(|i| i.viewport().fullscreen);
        if self.pending_full_screen.is_none()
            && let Some(actual) = reported
        {
            if self.session.view().zen.is_some() {
                return;
            }
            self.full_screen = actual;
            self.session.sync_full_screen(actual);
        }
    }

    fn observe_zoom(&mut self, ctx: &egui::Context) {
        if self.pending_maximized.is_none() {
            let vp = ctx.input(|i| i.viewport().maximized);
            if let Some(m) = vp {
                self.session.sync_maximized(m);
                self.maximized = m;
            }
        }
    }

    fn flush_zoom(&mut self, ctx: &egui::Context) {
        if let Some(target) = self.pending_maximized.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(target));
        }
    }
    fn flush_minimize(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.pending_front) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            return;
        }

        if std::mem::take(&mut self.pending_minimize) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        } else if let Some(value) = ctx.input(|i| i.viewport().minimized) {
            self.session.sync_minimized(value);
        }
    }

    fn flush_full_screen(&mut self, ctx: &egui::Context) {
        if let Some(target) = self.pending_full_screen.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(target));
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.observe_full_screen(ui.ctx());
        self.frames += 1;
        self.serve_agent();
        self.apply_appearance(ui.ctx());
        self.multiple.retain(|&k| {
            self.session
                .doc()
                .topic(k)
                .is_some_and(|topic| self.session.doc().find(&topic.id) == Some(k))
        });
        let ctx = ui.ctx().clone();
        if self.sheet >= self.session.doc().sheets().len() {
            self.sheet = 0;
        }

        for file in ctx.input(|i| i.raw.dropped_files.clone()) {
            let path = file.path().to_path_buf();
            let is_xmind = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("xmind"));
            if is_xmind {
                self.perform(Action::OpenPath(path));
            } else if let Some(parent) = self.selected.clone().or_else(|| self.root_id()) {
                let path_text = path.display().to_string();
                if path.is_dir() {
                    self.run(
                        "import.dragFolder",
                        json!({ "parent": parent, "path": path_text }),
                    );
                } else if path.is_file() {
                    self.run(
                        "import.dragFile",
                        json!({ "parent": parent, "path": path_text, "mode": "attachment" }),
                    );
                }
            }
        }
        if self.note_draft.is_none()
            && !self.show_home
            && !self.show_recent
            && !self.show_windows
            && !self.show_preferences
            && !self.show_keys
            && self.about.is_none()
            && self.preview_size().is_none()
            && (!ctx.embed_viewports() || self.session.view().pitch.is_none())
        {
            self.handle_shortcuts(&ctx);
        }

        let zen = self.session.view().zen.is_some();
        if zen {
            egui::Panel::top("zen").show(ui, |ui| self.zen_bar(ui));
        } else {
            if !self.native_menu {
                egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
            }
            egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
            if self.session.tab_bar_visible() {
                egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
            }
        }
        if let Access::ReadOnly(reason) = self.session.access() {
            let reason = reason.clone();
            egui::Panel::top("readonly").show(ui, |ui| {
                let message = self
                    .session
                    .run("file.legacyWarning", &Args::new())
                    .ok()
                    .and_then(|v| v["warning"].as_str().map(String::from))
                    .unwrap_or_else(|| format!("只读：{reason}。可以查看和另存，不能修改。"));
                ui.colored_label(ui.visuals().warn_fg_color, message);
            });
        }
        if !zen && (self.session.view().sheet_bar || self.session.view().status_bar) {
            egui::Panel::bottom("sheets").show(ui, |ui| self.sheet_bar(ui));
        }
        // 隐藏状态栏时，系统菜单模式下仍须显示错误和操作结果。
        if !zen
            && self.native_menu
            && !self.session.view().status_bar
            && let Some(message) = &self.status
        {
            egui::Panel::bottom("notice").show(ui, |ui| {
                ui.label(message);
            });
        }
        if self.search.is_some() {
            egui::Panel::top("search").show(ui, |ui| self.search_bar(ui));
        }

        if !zen {
            if self.session.view().beginner_mode {
                self.beginner_bar(ui);
            }
            self.auxiliary_selection(ui);
            self.relationship_selection(ui);
            self.summary_handles(ui);
            self.highlight_bar(ui);
        }
        self.refresh_layout(&ctx);
        if !zen {
            egui::Panel::right("format")
                .resizable(false)
                .exact_size(if self.session.view().format_panel.is_some() {
                    252.0
                } else {
                    28.0
                })
                .show(ui, |ui| self.format_panel(ui));
            if let Some(current) = self.session.view().navigation {
                egui::Panel::left("navigation")
                    .default_size(270.0)
                    .size_range(200.0..=420.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (name, title, cmd) in [
                                ("topic", "主题树", "view.navPanel.topic"),
                                ("notes", "笔记列表", "view.navPanel.notes"),
                                ("markers", "标签与标记", "view.navPanel.markers"),
                            ] {
                                if ui.selectable_label(current == name, title).clicked() {
                                    self.run(cmd, json!({}));
                                }
                            }
                        });
                        ui.separator();
                        match self.session.view().navigation {
                            Some("topic") => self.outline(ui),
                            Some("notes") => self.notes_panel(ui),
                            Some("markers") => self.tags_panel(ui),
                            _ => {}
                        }
                    });
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                if self.session.view().outliner {
                    self.outliner(ui);
                } else {
                    self.canvas(ui);
                }
            });

        self.pitch_window(&ctx);
        self.zen_popover(&ctx);
        self.zen_shortcuts(&ctx);
        self.show_preview(&ctx);
        self.home_dialog(&ctx);
        self.recent_dialog(&ctx);
        self.window_list_dialog(&ctx);
        self.preferences_dialog(&ctx);
        self.keys_dialog(&ctx);
        self.about_dialog(&ctx);
        self.note_dialog(&ctx);
        self.unsaved_dialog(&ctx);
        self.rename_dialog(&ctx);
        self.flush_zoom(&ctx);
        self.flush_full_screen(&ctx);
        self.flush_minimize(&ctx);
        self.typing = self.typing_text(&ctx);
    }

    // Ctrl+Tab 也会让普通按钮获得焦点，只有文本输入需要让出切页键。
    fn typing_text(&self, ctx: &egui::Context) -> bool {
        if self.relationship_draft.is_some() {
            return true;
        }
        if self.note_draft.is_some() {
            return true;
        }
        if self.editing.is_some() || self.rename.is_some() {
            return true;
        }
        let focused_id = ctx.memory(|m| m.focused());
        focused_id.is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut as Shortcut, Modifiers};
        // 带修饰键的快捷键取自菜单（见 menu.rs），菜单上写的和实际按的一致。
        // macOS 上挂了系统菜单时，这些键先被系统菜单接走，到不了这里；
        // 菜单项不可用时才落到这里，结果一样。
        for (key, cmd) in [
            (Key::Enter, "edit.lineBreak"),
            (Key::ArrowLeft, "edit.moveCaretStart"),
            (Key::ArrowRight, "edit.moveCaretEnd"),
        ] {
            if let Some(edit) = &self.editing
                && ctx.input_mut(|i| i.consume_shortcut(&Shortcut::new(Modifiers::COMMAND, key)))
            {
                self.run(cmd, json!({"topic":edit.topic}));
                return;
            }
        }
        let typing = self.typing_text(ctx);
        // 部分后端只发送剪贴板事件。文本框自行处理，画布不访问系统剪贴板。
        if !typing
            && let Some(action) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Cut => Some(Action::Cut),
                    egui::Event::Copy => Some(Action::Copy),
                    egui::Event::Paste(_) => Some(Action::Paste),
                    _ => None,
                })
            })
        {
            self.perform(action);
            return;
        }
        let mut global: Vec<(Shortcut, Action, bool)> = self
            .modifier_shortcuts()
            .into_iter()
            .map(|(shortcut, entry)| (shortcut.egui(), entry.action, entry.while_typing))
            .collect();
        // Windows 习惯用 Ctrl+Y 重做，菜单上只写 ⇧⌘Z。
        global.push((
            Shortcut::new(Modifiers::COMMAND, Key::Y),
            Action::Redo,
            false,
        ));
        for (shortcut, action, while_typing) in global {
            // 在输入框里，撤销、删除这类键交给输入框自己处理。
            if typing && !while_typing {
                // 避免 ⇧⌘- 落到允许在输入中执行的 ⌘-，触发缩小并提交标题。
                if action == Action::KeepTextOnly {
                    ctx.input_mut(|i| i.consume_shortcut(&shortcut));
                }
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                self.perform(action);
            }
        }
        if typing || ctx.egui_wants_keyboard_input() || self.pending.is_some() {
            return;
        }

        let none = Modifiers::NONE;
        let plain = [
            (
                Shortcut::new(Modifiers::SHIFT, Key::Enter),
                Action::AddSibling { before: true },
            ),
            (Shortcut::new(none, Key::Tab), Action::AddChild),
            (
                Shortcut::new(none, Key::Enter),
                Action::AddSibling { before: false },
            ),
            (Shortcut::new(none, Key::Delete), Action::Delete),
            (Shortcut::new(none, Key::Backspace), Action::Delete),
            (Shortcut::new(none, Key::F2), Action::StartEdit),
            (Shortcut::new(none, Key::Space), Action::StartEdit),
        ];
        for (shortcut, action) in plain {
            if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                self.perform(action);
                return;
            }
        }
        if self.session.view().outliner {
            for (key, command) in [
                (Key::ArrowUp, "outline.multiSelectUp"),
                (Key::ArrowDown, "outline.multiSelectDown"),
            ] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, key)) {
                    self.outline_extend(command);
                    return;
                }
            }
        }
        for (key, direction) in [
            (Key::ArrowUp, "up"),
            (Key::ArrowDown, "down"),
            (Key::ArrowLeft, "left"),
            (Key::ArrowRight, "right"),
        ] {
            if !self.session.view().outliner
                && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, key))
            {
                self.run("select.extend", json!({"direction":direction}));
                return;
            }
            if ctx.input_mut(|i| i.consume_key(none, key)) {
                if self.session.view().outliner && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                    self.outline_step(key == Key::ArrowDown);
                } else {
                    self.run("select.navigate", json!({"direction":direction}));
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(none, Key::Escape)) {
            if self.session.view().zen.is_some() {
                self.perform(Action::ToggleZen);
                return;
            }
            self.select_one(None);
        }

        // 选中主题后直接打字：开始编辑并替换原标题。
        if self.selected.is_some() {
            let typed: String = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::Text(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect()
            });
            if !typed.trim().is_empty()
                && let Some(id) = self.selected.clone()
            {
                self.start_edit(&id, Some(&typed));
            }
        }
    }

    /// 窗口里的菜单栏（不用系统菜单栏时，即 Windows 等）。内容和系统菜单同源。
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let menus = self.menus();
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in &menus {
                ui.menu_button(menu.title, |ui| {
                    for item in &menu.items {
                        match item {
                            MenuItem::Separator => {
                                ui.separator();
                            }
                            MenuItem::Entry(entry) => {
                                let keys = entry
                                    .shortcut
                                    .map(|s| ui.ctx().format_shortcut(&s.egui()))
                                    .unwrap_or_default();
                                let button = egui::Button::new(entry.label).shortcut_text(keys);
                                if ui.add_enabled(entry.enabled, button).clicked() {
                                    chosen = Some(entry.action.clone());
                                    ui.close();
                                }
                            }
                        }
                    }
                });
            }
            if let Some(status) = &self.status {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(status).weak());
                });
            }
        });
        if let Some(action) = chosen {
            self.perform(action);
        }
    }

    fn cache_counts(&mut self, result: &Value) {
        self.counts = (result["enabled"] == true).then(|| {
            (
                (self.epoch, self.sheet, self.session.doc().revision()),
                format!(
                    "{} 个主题 · {} 字 · {} 字符",
                    result["topics"], result["words"], result["characters"]
                ),
            )
        });
    }

    /// 根据 session 外观设置同步 egui 主题
    fn apply_appearance(&self, ctx: &egui::Context) {
        let pref = match self
            .session
            .view()
            .zen
            .map(|_| self.session.view().zen_style)
        {
            Some("dark" | "black") => egui::ThemePreference::Dark,
            Some("light" | "white") => egui::ThemePreference::Light,
            _ => match self.session.appearance() {
                "dark" => egui::ThemePreference::Dark,
                "default" => egui::ThemePreference::Light,
                _ => egui::ThemePreference::System,
            },
        };
        let current = ctx.options(|o| o.theme_preference);
        if current != pref {
            ctx.set_theme(pref);
            ctx.request_repaint();
        }
    }

    fn sheet_bar(&mut self, ui: &mut egui::Ui) {
        let stamp = (self.epoch, self.sheet, self.session.doc().revision());
        if self
            .counts
            .as_ref()
            .is_some_and(|(stamp_before, _)| *stamp_before != stamp)
        {
            let mut args = Args::new();
            args.insert("sheet".into(), json!(self.sheet));
            match self.session.run("map.topicCount", &args) {
                Ok(result) => self.cache_counts(&result),
                Err(_) => self.counts = None,
            }
        }
        let mut chosen = None;
        let titles: Vec<String> = self
            .session
            .doc()
            .sheets()
            .iter()
            .map(|sheet| sheet.title.clone().unwrap_or_default())
            .collect();
        let several = titles.len() > 1;
        ui.horizontal(|ui| {
            if self.session.view().sheet_bar {
                for (index, title) in titles.iter().enumerate() {
                    let label = if title.is_empty() {
                        "未命名画布"
                    } else {
                        title
                    };
                    let tab = ui.selectable_label(index == self.sheet, label);
                    if tab.clicked() {
                        chosen = Some(Action::SwitchSheet(index));
                    }
                    if tab.double_clicked() {
                        chosen = Some(Action::RenameSheet(index));
                    }
                    tab.context_menu(|ui| {
                        if ui.button("拷贝画布").clicked() {
                            chosen = Some(Action::CopySheet(index));
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                self.session.has_copied_sheet()
                                    && matches!(self.session.access(), Access::Editable),
                                egui::Button::new("粘贴画布"),
                            )
                            .clicked()
                        {
                            chosen = Some(Action::PasteSheet(index));
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                matches!(self.session.access(), Access::Editable),
                                egui::Button::new("复制画布"),
                            )
                            .clicked()
                        {
                            chosen = Some(Action::DuplicateSheet(index));
                            ui.close();
                        }
                        if ui.button("重命名…").clicked() {
                            chosen = Some(Action::RenameSheet(index));
                            ui.close();
                        }
                        if ui.add_enabled(several, egui::Button::new("删除")).clicked() {
                            chosen = Some(Action::RemoveSheet(index));
                            ui.close();
                        }
                    });
                }
                if ui.button("＋").on_hover_text("新画布").clicked() {
                    chosen = Some(Action::AddSheet);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.session.view().status_bar {
                    return;
                }
                let mut percent = (self.view.zoom * 100.0).round() as u32;
                let previous = percent;
                ui.menu_button("比例", |ui| {
                    ui.menu_button("默认缩放", |ui| {
                        let current = self.session.default_zoom();
                        for pct in Session::DEFAULT_ZOOMS {
                            if ui
                                .selectable_label(current == pct, format!("默认 {pct}%"))
                                .clicked()
                            {
                                self.run("pref.defaultZoom", json!({"percent":pct}));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    for value in [25, 50, 80, 100, 120, 150, 200, 300, 400] {
                        if ui
                            .selectable_value(&mut percent, value, format!("{value}%"))
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
                ui.add(
                    egui::DragValue::new(&mut percent)
                        .range(10..=400)
                        .suffix("%"),
                )
                .on_hover_text("拖动调整，点击输入比例");
                if previous != percent {
                    self.run("view.zoomScale", json!({"percent":percent}));
                }
                // 用系统菜单栏时窗口里没有菜单栏，状态消息改放在这里。
                if self.native_menu
                    && let Some(status) = &self.status
                {
                    ui.label(egui::RichText::new(status).weak());
                }
                if let Some(layout) = &self.layout {
                    if self.single_visible_floating() {
                        ui.label("已选附属主题 1");
                    } else if !self.multiple.is_empty() {
                        ui.label(format!("已选 {} 个主题", self.multiple.len()));
                    }
                    let label = self
                        .counts
                        .as_ref()
                        .map(|(_, label)| label.clone())
                        .unwrap_or_else(|| format!("可见 {} 个主题", layout.nodes.len()));
                    if ui
                        .button(label)
                        .on_hover_text("切换可见主题数和整张画布的标题统计")
                        .clicked()
                    {
                        chosen = Some(Action::ToggleCounts);
                    }
                    if let Some(name) = &layout.unsupported_structure {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("结构 {name} 还没实现，暂按思维导图显示"),
                        );
                    }
                    if layout.skipped_aux > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("{} 个概要、标注或自由主题暂不显示", layout.skipped_aux),
                        );
                    }
                }
            });
        });
        if let Some(action) = chosen {
            self.perform(action);
        }
    }

    fn tags_panel(&mut self, ui: &mut egui::Ui) {
        let rows = self.session.tag_rows();
        if rows.is_empty() {
            ui.label("没有标签或标记");
        }
        let mut target = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (page, topic, kind, value) in rows {
                let category = if kind == "labels" { "标签" } else { "标记" };
                let label = format!("{category} · {value}　{} · {}", page + 1, topic.title_str());
                if ui
                    .selectable_label(self.selected.as_deref() == Some(&topic.id), label)
                    .clicked()
                {
                    target = Some((page, topic.id.clone()));
                }
            }
        });
        if let Some((page, id)) = target {
            self.commit_edit();
            self.switch_sheet(page);
            self.center_root = false;
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
    }

    fn edit_relationship(&mut self, ui: &mut egui::Ui) {
        let id = match self.relationships.first() {
            Some(r) => r,
            None => return,
        };
        let Some(draft) = self.relationship_draft.as_mut() else {
            return;
        };
        let label = ui.label("联系文字");
        ui.text_edit_singleline(draft)
            .labelled_by(label.id)
            .request_focus();
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.relationship_draft = None;
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) || ui.button("确定修改联系").clicked()
        {
            let args = json!({
                "sheet": self.sheet, "relationship": id, "title": draft
            });
            if self.run("rel.editTitle", args).is_some() {
                self.relationship_draft = None;
            }
        }
    }
    fn begin_relationship_edit(&mut self) {
        if let [id] = self.relationships.as_slice()
            && matches!(self.session.access(), Access::Editable)
            && let Some(item) = self.session.doc().sheets()[self.sheet]
                .extra
                .get("relationships")
                .and_then(Value::as_array)
                .and_then(|a| a.iter().find(|v| v["id"] == id.as_str()))
        {
            self.relationship_draft = Some(item["title"].as_str().unwrap_or_default().to_owned());
        }
    }
    // 画布上能直接点选的自由主题在状态栏显示选区，避免插入时顶部面板把落点推开。
    fn relationship_selection(&mut self, ui: &mut egui::Ui) {
        if self.relationship_draft.is_some() {
            egui::Panel::top("rel_edit").show(ui, |ui| {
                ui.horizontal(|ui| self.edit_relationship(ui));
            });
            return;
        }
        if self.relationships.is_empty() {
            return;
        }
        let rel_val = self.session.doc().sheets()[self.sheet]
            .extra
            .get("relationships")
            .and_then(|v| v.as_array());
        // 构建 id→title 映射，缺标题时显示 id
        let mut map: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        if let Some(arr) = rel_val {
            for item in arr {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    let title = item
                        .get("title")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(id);
                    map.insert(id, title);
                }
            }
        }
        self.relationships
            .retain(|id| map.contains_key(id.as_str()));
        let n = self.relationships.len();
        if n == 0 {
            return;
        }
        let mut clear = false;
        let mut selected_id: Option<String> = None;
        let mut edit = false;
        let mut reset = None;
        egui::Panel::top("rel_sel").show(ui, |panel_ui| {
            panel_ui.horizontal(|h| {
                if h.button("取消选择").clicked() {
                    clear = true;
                }
                h.label(format!("已选联系 {}", n));
                if n == 1 && matches!(self.session.access(), Access::Editable) {
                    edit = h.button("编辑联系标题").clicked();
                    if h.button("重设控制点").clicked() {
                        reset = self.relationships.first().cloned();
                    }
                }
                egui::ScrollArea::horizontal().show(h, |sa| {
                    sa.horizontal(|row| {
                        for id in &self.relationships {
                            let title = map.get(id.as_str()).copied().unwrap_or(id);
                            let button = row.button(title);
                            if matches!(self.session.access(), Access::Editable) {
                                button.context_menu(|ui| {
                                    if ui.button("重设控制点").clicked() {
                                        reset = Some(id.clone());
                                        ui.close();
                                    }
                                    if ui.button("编辑联系文字").clicked() {
                                        selected_id = Some(id.clone());
                                        edit = true;
                                        ui.close();
                                    }
                                });
                            }
                            if button.clicked() {
                                selected_id = Some(id.clone());
                            }
                        }
                    });
                });
            });
        });
        if clear {
            self.relationships.clear();
        } else if let Some(id) = selected_id {
            self.relationships = vec![id];
        }
        if let Some(id) = reset {
            self.run("rel.resetPoints", json!({"relationship":id}));
        }
        if edit {
            self.begin_relationship_edit();
        }
    }
    fn single_visible_floating(&self) -> bool {
        self.multiple.is_empty()
            && !self.session.view().outliner
            && self.selected_topic().is_some_and(|t| {
                matches!(t.slot(),mm_model::Slot::Aux(k) if k=="detached")
                    && self.topic_screen_rect(&t.id).is_some()
            })
    }

    // 附属对象没有画布节点时仍显示可见的选区，便于在多选中定位单个对象。
    fn auxiliary_selection(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let mut objects: Vec<_> = self
            .selected_key()
            .into_iter()
            .chain(self.multiple.iter().copied())
            .filter_map(|k| doc.topic(k))
            .filter(|t| matches!(t.slot(), mm_model::Slot::Aux(_)))
            .collect();
        if objects.is_empty() || self.single_visible_floating() {
            return;
        }
        objects.sort_by_key(|t| &t.id);
        let mut chosen = None;
        let mut clear = false;
        egui::Panel::top("aux_selected").show(ui, |ui| {
            ui.horizontal(|ui| {
                clear = ui.button("取消选择").clicked();
                ui.label(format!("已选附属主题 {}", objects.len()));
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    for topic in objects {
                        let title = topic.title_str();
                        if ui
                            .button(if title.is_empty() { &topic.id } else { title })
                            .clicked()
                        {
                            chosen = Some(topic.id.clone());
                        }
                    }
                });
            });
        });
        if clear || chosen.is_some() {
            self.select_one(chosen);
        }
    }
    fn notes_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("笔记");
        let mut filter = self.session.view().note_filter.clone();
        if ui
            .add(egui::TextEdit::singleline(&mut filter).hint_text("搜索所有画布的笔记"))
            .changed()
        {
            self.run("view.navPanel.notes", json!({"enabled":true,"text":filter}));
        }
        let rows = self.session.note_rows();
        if rows.is_empty() {
            ui.label(if filter.is_empty() {
                "没有笔记"
            } else {
                "没有匹配的笔记"
            });
        }
        let mut target = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for r in rows {
                let label = format!(
                    "{} · {}\n{}",
                    r.sheet + 1,
                    r.topic.title_str(),
                    r.content.unwrap_or("该笔记没有纯文本预览")
                );
                if ui
                    .selectable_label(self.selected.as_deref() == Some(&r.topic.id), label)
                    .clicked()
                {
                    target = Some((r.sheet, r.topic.id.clone()));
                }
            }
        });
        if let Some((sheet, id)) = target {
            self.commit_edit();
            self.switch_sheet(sheet);
            self.center_root = false;
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
    }

    fn outline(&mut self, ui: &mut egui::Ui) {
        let Some(layout) = &self.layout else { return };
        let doc = self.session.doc();
        let selected = self.selected_key();
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let mut clicked = None;
        ui.heading("大纲");
        // 标题太长就截断，不把侧栏撑宽。
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            row_height,
            layout.nodes.len(),
            |ui, rows| {
                for node in &layout.nodes[rows] {
                    let Some(topic) = doc.topic(node.topic) else {
                        continue;
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(node.depth.min(24) as f32 * 14.0);
                        let mut title = topic.title_str().replace('\n', " ");
                        if title.is_empty() {
                            title = "（空）".into();
                        }
                        if node.depth == 0
                            && let Some(sheet) = doc
                                .sheets()
                                .get(self.sheet)
                                .and_then(|s| s.title.as_deref())
                        {
                            title = format!("{sheet} · {title}");
                        }
                        if node.hidden > 0 {
                            title = format!("{title}　+{}", node.hidden);
                        }
                        if ui
                            .selectable_label(
                                selected == Some(node.topic) || self.multiple.contains(&node.topic),
                                title,
                            )
                            .clicked()
                        {
                            clicked = Some(topic.id.clone());
                        }
                    });
                }
            },
        );
        if let Some(id) = clicked {
            self.commit_edit();
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
    }

    fn preview_image(&mut self, args: &Args) -> Result<Value, mm_session::CommandError> {
        let result = self.session.run("image.preview", args)?;
        let entry = result
            .get("entry")
            .and_then(Value::as_str)
            .ok_or_else(|| mm_session::CommandError::BadArgs("缺少 entry".into()))?;
        let bytes = self
            .session
            .package()
            .entry_bytes(entry)?
            .ok_or_else(|| mm_session::CommandError::BadArgs("包内找不到资源".into()))?;

        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| mm_session::CommandError::BadArgs(e.to_string()))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let img = reader
            .decode()
            .map_err(|e| mm_session::CommandError::BadArgs(e.to_string()))?;

        let (w, h) = (img.width(), img.height());
        let rgba = img.to_rgba8();
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
        self.preview = Some(color_image);
        self.preview_texture = None;
        Ok(result)
    }

    fn show_preview(&mut self, ctx: &egui::Context) {
        if let Some(image) = self.preview.take() {
            self.preview_texture = Some(ctx.load_texture("preview", image, Default::default()));
        }
        let Some(texture) = self.preview_texture.as_ref() else {
            return;
        };
        let mut should_close = false;
        let response = egui::Modal::new(egui::Id::unique("image_preview")).show(ctx, |ui| {
            let avail = ctx.content_rect().size() - egui::vec2(40.0, 84.0);
            let tex_size = texture.resolution_vec2();
            let scale = (avail.x / tex_size.x)
                .min(avail.y / tex_size.y)
                .clamp(0.0, 1.0);
            let size = tex_size * scale;
            ui.image((texture.id(), size));
            if ui.button("关闭预览").clicked() {
                should_close = true;
            }
        });

        if should_close || response.should_close() {
            self.preview_texture = None;
        }
    }

    pub fn preview_size(&self) -> Option<[usize; 2]> {
        self.preview
            .as_ref()
            .map(|im| im.resolution())
            .or_else(|| self.preview_texture.as_ref().map(|t| t.resolution()))
    }

    fn home_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_home {
            return;
        }
        let mut action: Option<Action> = None;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("home")).show(ctx, |ui| {
            ui.heading("本地主页");
            if ui.button("新建导图").clicked() {
                action = Some(Action::New);
            }
            if ui.button("打开文件…").clicked() {
                action = Some(Action::Open);
            }
            if ui.button("最近文件").clicked() {
                action = Some(Action::OpenRecent);
            }
            if ui.button("搜索导图与文件夹").clicked() {
                self.run("home.search", json!({}));
            }
            if ui.button("返回编辑").clicked() {
                close = true;
            }
        });
        if let Some(a) = action {
            self.show_home = false;
            self.perform(a);
        } else if close || response.should_close() {
            self.show_home = false;
        }
    }
    fn recent_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_recent {
            return;
        }
        let mut selected: Option<String> = None;
        let mut should_close = false;
        let response = egui::Modal::new(egui::Id::unique("recent")).show(ctx, |ui| {
            ui.heading("最近文件");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.recent_query)
                        .hint_text("搜索导图与文件夹"),
                );
                if !self.recent_query.is_empty() && ui.button("清除搜索").clicked() {
                    self.recent_query.clear();
                }
            });
            let mut args = Args::new();
            args.insert("query".into(), json!(self.recent_query));
            let search = if self.recent_query.is_empty() {
                self.session.run("file.openRecent", &Args::new())
            } else {
                self.session.run("home.search", &args)
            };
            let result = match search {
                Ok(v) => v,
                Err(e) => {
                    ui.label(format!("搜索失败，{e}"));
                    return;
                }
            };
            let folders: Vec<String> = result
                .get("folders")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();

            let paths: Vec<String> = result
                .get("paths")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            ui.horizontal(|ui| {
                if ui.selectable_label(!self.recent_grid, "列表").clicked() {
                    self.run("home.recent", json!({"grid": false}));
                }
                if ui.selectable_label(self.recent_grid, "栅格").clicked() {
                    self.run("home.recent", json!({"grid": true}));
                }
            });
            ui.separator();

            egui::ScrollArea::vertical()
                .max_height(350.0)
                .show(ui, |ui| {
                    for folder in &folders {
                        ui.label(format!("文件夹　{folder}"));
                    }
                    if paths.is_empty() {
                        ui.label(if self.recent_query.trim().is_empty() {
                            "暂无最近文件"
                        } else {
                            "未找到匹配项"
                        });
                    } else if self.recent_grid {
                        egui::Grid::new("recent_grid").show(ui, |ui| {
                            for (i, path) in paths.iter().enumerate() {
                                let name = std::path::Path::new(path)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(path);
                                ui.push_id(path.as_str(), |ui| {
                                    ui.vertical(|ui| {
                                        if ui
                                            .add_sized(
                                                [150.0, 56.0],
                                                egui::Button::new(name).truncate(),
                                            )
                                            .on_hover_text(path)
                                            .clicked()
                                        {
                                            selected = Some(path.clone());
                                        }
                                        if ui.button("显示位置").clicked() {
                                            self.run("home.openFolder", json!({"path":path}));
                                        }
                                    });
                                });
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    } else {
                        for path in &paths {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized(
                                        [330., 24.],
                                        egui::Button::new(path.as_str()).truncate(),
                                    )
                                    .on_hover_text(path)
                                    .clicked()
                                {
                                    selected = Some(path.clone());
                                }
                                if ui.button("显示位置").clicked() {
                                    self.run("home.openFolder", json!({"path": path}));
                                }
                            });
                        }
                    }
                });
            if self.recent_query.trim().is_empty()
                && !paths.is_empty()
                && ui.button("清空最近打开").clicked()
            {
                self.perform(Action::ClearRecent);
            }
            if ui.button("关闭列表").clicked() {
                should_close = true;
            }
        });
        if should_close || response.should_close() {
            self.show_recent = false;
        }
        if let Some(path) = selected {
            self.show_recent = false;
            self.perform(Action::OpenPath(PathBuf::from(path)));
        }
    }
    fn window_list_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_windows {
            return;
        }
        let v = match self.session.run("window.list", &Args::new()) {
            Ok(v) => v,
            Err(_) => return,
        };
        let Some(files) = v["files"].as_array() else {
            return;
        };
        let active = v["active"].as_u64().unwrap_or(0) as usize;
        let mut selected: Option<usize> = None;

        let response = egui::Modal::new(egui::Id::unique("windows")).show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(350.0)
                .show(ui, |ui| {
                    for (i, f) in files.iter().enumerate() {
                        let title = f["title"].as_str().unwrap_or("未命名");
                        let dirty = if f["dirty"].as_bool().unwrap_or(false) {
                            " ●"
                        } else {
                            ""
                        };
                        if ui
                            .selectable_label(
                                i == active,
                                format!("文件 {} · {}{}", i + 1, title, dirty),
                            )
                            .clicked()
                        {
                            selected = Some(i);
                        }
                    }
                });
            ui.button("关闭列表").clicked()
        });
        if let Some(i) = selected {
            self.show_windows = false;
            self.run("window.list", json!({"activateIndex": i}));
        } else if response.inner || response.should_close() {
            self.show_windows = false;
        }
    }

    fn preferences_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_preferences {
            return;
        }

        let response = egui::Modal::new(egui::Id::unique("prefs")).show(ctx, |ui| {
            ui.heading("偏好设置");
            ui.add_space(8.0);
            ui.label("外观模式");
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [("auto", "跟随系统"), ("default", "浅色"), ("dark", "深色")]
                {
                    if ui
                        .selectable_label(self.session.appearance() == mode, label)
                        .clicked()
                    {
                        self.run("pref.appearance", json!({"mode": mode}));
                    }
                }
            });
            ui.add_space(4.0);
            ui.label("浮动工具栏");
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    ("always", "始终"),
                    ("reclick", "再次点击"),
                    ("never", "从不"),
                ] {
                    if ui
                        .selectable_label(self.session.floating_toolbar_mode() == mode, label)
                        .clicked()
                    {
                        self.run("pref.floatingToolbar", json!({"mode": mode}));
                    }
                }
            });
            ui.add_space(4.0);
            ui.label("默认缩放");
            ui.horizontal_wrapped(|ui| {
                for z in Session::DEFAULT_ZOOMS {
                    let pct = format!("{}%", z);
                    if ui
                        .selectable_label(self.session.default_zoom() == z, pct)
                        .clicked()
                    {
                        self.run("pref.defaultZoom", json!({"percent": z}));
                    }
                }
            });
            ui.add_space(4.0);
            // 设置对话框中两组复选框
            let mut guide = self.session.always_guideline();
            if ui.checkbox(&mut guide, "始终显示智能辅助线").changed() {
                self.run("pref.guideline", json!({"enabled": guide}));
            }

            let mut add_topic = self.session.add_topic_button();
            if ui.checkbox(&mut add_topic, "显示添加主题按钮").changed() {
                self.run("pref.addTopicButton", json!({"enabled": add_topic}));
            }
            ui.add_space(8.0);
            ui.button("完成设置").clicked()
        });
        if response.inner || response.should_close() {
            self.show_preferences = false;
        }
    }
    fn keys_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_keys {
            return;
        }

        let response = egui::Modal::new(egui::Id::unique("keys")).show(ctx, |ui| {
            ui.heading("快捷键助手");
            ui.horizontal(|ui| {
                for p in ["导图", "大纲", "演说"] {
                    if ui.selectable_label(self.key_page == p, p).clicked() {
                        self.key_page = p.to_string();
                    }
                }
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.key_query).hint_text("搜索名称、命令或快捷键"),
            );
            ui.label("优先显示本机菜单快捷键，其余为 Mac 默认键位参考。");
            let mut args = Args::new();
            args.insert("page".into(), json!(self.key_page));
            args.insert("query".into(), json!(self.key_query));
            let shortcuts: std::collections::HashMap<_, _> = self
                .menus()
                .iter()
                .flat_map(|m| m.entries())
                .filter_map(|e| {
                    Some((
                        e.action.command()?,
                        ctx.format_shortcut(&e.shortcut?.egui()),
                    ))
                })
                .collect();
            if let Ok(result) = self.session.run("tools.keyAssist", &args) {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        let Some(items) = result["items"].as_array() else {
                            return;
                        };
                        if items.is_empty() {
                            ui.label("无匹配结果");
                        }
                        for it in items {
                            ui.horizontal(|ui| {
                                ui.label(it["title"].as_str().unwrap_or(""));
                                let actual = it["id"].as_str().and_then(|id| shortcuts.get(id));
                                ui.label(
                                    actual
                                        .map(String::as_str)
                                        .or_else(|| it["shortcut"].as_str())
                                        .unwrap_or_default(),
                                );
                                if it["connected"].as_bool() != Some(true) {
                                    ui.colored_label(egui::Color32::GRAY, "未接通");
                                }
                            });
                        }
                    });
            }
            ui.button("关闭助手").clicked()
        });
        if response.inner || response.should_close() {
            self.show_keys = false;
        }
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        let Some(v) = &self.about else {
            return;
        };
        let response = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
            ui.heading("关于 Mindmap");

            for (k, label) in [("version", "版本"), ("os", "系统"), ("arch", "架构")] {
                if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
                    ui.label(format!("{label}  {s}"));
                }
            }
            ui.button("关闭关于").clicked()
        });
        if response.inner || response.should_close() {
            self.about = None;
        }
    }
    fn note_dialog(&mut self, ctx: &egui::Context) {
        let Some((topic, mut new_text, first_open)) = self.note_draft.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;

        egui::Modal::new(egui::Id::unique("note_draft")).show(ctx, |ui| {
            let heading_resp = ui.heading("主题笔记");
            if let Some(msg) = &self.status {
                ui.label(msg);
            }
            let te = egui::TextEdit::multiline(&mut new_text)
                .desired_rows(6)
                .desired_width(400.0);
            let response = ui.add(te).labelled_by(heading_resp.id);
            if first_open {
                response.request_focus();
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!new_text.is_empty(), egui::Button::new("保存笔记"))
                    .clicked()
                {
                    save = true;
                }
                if ui.button("取消笔记").clicked() {
                    cancel = true;
                }
            });
        });

        // Esc 取消
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }

        if cancel
            || (save
                && self
                    .run("insert.note", json!({"topic":topic,"text":new_text}))
                    .is_some())
        {
            return;
        }
        self.note_draft = Some((topic, new_text, false));
    }
    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.heading("有未保存的修改");
            ui.label(format!(
                "「{}」的修改还没有保存。",
                self.window_title().trim_start_matches("● ")
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("保存").clicked() {
                    choice = Some(0);
                }
                if ui.button("不保存").clicked() {
                    choice = Some(1);
                }
                if ui.button("取消").clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                // 保存失败或取消了保存对话框，就不继续，免得丢修改。
                if self.save() {
                    self.proceed(pending);
                }
            }
            Some(1) => {
                self.pending = None;
                self.proceed(pending);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut rename) = self.rename.take() else {
            return;
        };
        let mut done = None;
        egui::Modal::new(egui::Id::unique("rename-sheet")).show(ctx, |ui| {
            ui.heading("重命名画布");
            let field = ui.text_edit_singleline(&mut rename.text);
            if rename.focus {
                field.request_focus();
                rename.focus = false;
            }
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if ui.button("确定").clicked() || entered {
                    done = Some(true);
                }
                if ui.button("取消").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(true) => {
                self.run(
                    "sheet.rename",
                    json!({ "sheet": rename.sheet, "title": rename.text }),
                );
            }
            Some(false) => {}
            None => self.rename = Some(rename),
        }
    }
}

impl Editing {
    fn apply_caret(&mut self, ctx: &egui::Context, id: egui::Id) {
        use egui::text::{CCursor, CCursorRange};
        if let Some(index) = self.caret.take() {
            let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(
                    index.min(self.text.chars().count()),
                ))));
            state.store(ctx, id);
        }
        self.selection = egui::TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let span = r.as_sorted_char_range();
                span.start.0..span.end.0
            });
    }
}

impl App {
    /// 切换标签页：执行命令后调整 tabs 长度，
    /// 索引变化时保存旧页 UI 并恢复新页，首次新页 center_root=true。
    fn change_tab(&mut self, id: &str, args: &Args) -> Result<Value, mm_session::CommandError> {
        let old = self.session.tab_index();
        let result = self.session.run(id, args)?;
        let new = self.session.tab_index();

        if old != new {
            let zoom = self.session.zoom();
            self.tabs
                .resize_with(self.session.tabs().count(), || TabUi {
                    view: View {
                        zoom,
                        ..Default::default()
                    },
                    center_root: true,
                    ..Default::default()
                });
            self.tabs[old] = TabUi {
                sheet: std::mem::take(&mut self.sheet),
                selected: std::mem::take(&mut self.selected),
                multiple: std::mem::take(&mut self.multiple),
                relationships: std::mem::take(&mut self.relationships),
                canvas_focus: self.canvas_focus.take(),
                outline_range: std::mem::take(&mut self.outline_range),
                view: std::mem::take(&mut self.view),
                center_root: std::mem::take(&mut self.center_root),
                search: std::mem::take(&mut self.search),
                highlight: std::mem::take(&mut self.highlight),
                reveal: std::mem::take(&mut self.reveal),
            };
            self.restore_tab(new);
        }
        Ok(result)
    }

    fn beginner_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("quick_start").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("快速入门");
                if matches!(self.session.access(), Access::ReadOnly(_)) {
                    ui.label("只读模式，可通过主题导航浏览内容");
                } else if self.is_editing() {
                    ui.label("Enter 确认，Esc 取消编辑");
                } else if self.selected().is_none() {
                    ui.label("单击选中主题，双击修改标题");
                } else {
                    ui.label(
                        "按空格改标题，按 Tab 添加子主题。用「视图」中的「适应窗口」查看全图。",
                    );
                }
                if ui.button("关闭提示").clicked() {
                    self.perform(Action::ToggleBeginner);
                }
            });
        });
    }

    /// 标签栏：横向滚动，每页显示带序号标题和脏标记，
    /// 点击触发 ActivateTab，末尾加号触发 NewTab。
    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // 收集标签信息（避免迭代器借用冲突）
            let tab_infos: Vec<(String, bool)> = self
                .session
                .tabs()
                .enumerate()
                .map(|(i, s)| {
                    let title = s
                        .path()
                        .and_then(|p| p.file_name())
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "未命名".to_owned());
                    (format!("{} · {title}", i + 1), s.is_dirty())
                })
                .collect();

            let current = self.session.tab_index();

            // 横向滚动区域
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, (title, dirty)) in tab_infos.into_iter().enumerate() {
                        let label = if dirty {
                            format!("{} ●", title)
                        } else {
                            title
                        };

                        let response = ui.selectable_label(i == current, label);
                        if response.clicked() && i != current {
                            self.perform(Action::ActivateTab(i));
                        }
                    }

                    // 加号按钮：新建标签页
                    if ui.button("+").clicked() {
                        self.perform(Action::NewTab);
                    }
                });
            });
        });
    }

    /// 从指定序号（含自身）向后查找第一个脏页，
    /// 找到则激活该页并设置 pending quit，
    /// 没有脏页则直接退出。
    fn confirm_quit_from(&mut self, start: usize) {
        // 借用结束后再调用 run，避免双重借用
        let dirty_index = self
            .session
            .tabs()
            .enumerate()
            .skip(start)
            .find(|(_, s)| s.is_dirty())
            .map(|(i, _)| i);

        match dirty_index {
            Some(index) => {
                // 激活脏页并挂起退出
                if self
                    .run("file.newTab", json!({"activateIndex": index}))
                    .is_none()
                {
                    return;
                }
                self.pending = Some(Pending::Quit);
            }
            None => {
                // 所有页均无脏修改，直接退出
                self.quit = true;
            }
        }
    }
}

impl App {
    pub fn should_close_window(&self) -> bool {
        self.close_window
    }
    fn restore_tab(&mut self, new: usize) {
        self.preview = None;
        self.preview_texture = None;
        let page = std::mem::take(&mut self.tabs[new]);
        self.sheet = page.sheet;
        self.toolbar_reclicked = false;
        self.selected = page.selected;
        self.multiple = page.multiple;
        self.relationships = page.relationships;
        self.canvas_focus = page.canvas_focus;
        self.outline_range = page.outline_range;
        self.view = page.view;
        self.center_root = page.center_root;
        self.search = page.search;
        self.highlight = page.highlight;
        self.reveal = page.reveal;
        self.drag = None;
        self.summary_edge_drag = None;
        self.layout = None;
        self.layout_stamp = None;
        self.counts = None;
        self.epoch += 1;
        self.session.sync_full_screen(self.full_screen);
    }
    fn after_close(&mut self, old: usize) {
        self.tabs
            .resize_with(self.session.tabs().count() + 1, || TabUi {
                center_root: true,
                ..Default::default()
            });
        self.tabs.remove(old);
        self.restore_tab(self.session.tab_index());
    }
    fn close_current(&mut self, args: &Args) -> Result<Value, mm_session::CommandError> {
        if self.pending.is_some() || self.rename.is_some() || self.editing.is_some() {
            return Err(mm_session::CommandError::BadArgs(String::from(
                "存在待确认操作、重命名或编辑状态",
            )));
        }
        let old = self.session.tab_index();
        let mut result = self.session.run("file.closeWindow", args)?;
        if result["needsConfirmation"] == true {
            self.pending = Some(Pending::CloseTab);
            return Ok(result);
        }
        if result["tabClosed"] == true {
            self.after_close(old);
        } else {
            self.close_window = true;
            result["windowCloseRequested"] = json!(true);
        }
        Ok(result)
    }
}

impl App {
    fn summary_handles(&mut self, ui: &mut egui::Ui) {
        if !matches!(self.session.access(), Access::Editable) {
            return;
        }
        let topic = match self.selected_key() {
            Some(t) => t,
            None => return,
        };
        let (parent, _idx, start, end) = match self.session.doc().summary_range(topic) {
            Ok(v) => v,
            Err(_) => return,
        };
        let parent_topic = match self.session.doc().topic(parent) {
            Some(t) => t,
            None => return,
        };
        let len = parent_topic.children().len();
        let id = match self.selected_id() {
            Some(id) => id,
            None => return,
        };
        let (mut cur_start, mut cur_end) = match &self.summary_drag {
            Some((key, s, e)) if *key == topic && *e < len => (*s, *e),
            _ => (start, end),
        };
        egui::Panel::top("summary_range").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Slider::new(&mut cur_start, 0..=cur_end)
                        .text("概要起点")
                        .show_value(false),
                );
                ui.label(format!("{}", cur_start + 1));
                ui.add(
                    egui::Slider::new(&mut cur_end, cur_start..=(len - 1))
                        .text("概要终点")
                        .show_value(false),
                );
                ui.label(format!("{}", cur_end + 1));
            });
        });
        self.summary_drag = None;
        if cur_start != start || cur_end != end {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                return;
            }
            if ui.input(|i| i.pointer.primary_down()) {
                self.summary_drag = Some((topic, cur_start, cur_end));
                return;
            }
            self.run(
                "summary.resize",
                json!({"topic": id, "start": cur_start, "end": cur_end}),
            );
        }
    }
}
