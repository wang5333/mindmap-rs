//! 编辑会话：一个打开的文档，加上命令、事务、撤销重做和安全保存。
//!
//! 界面、命令行和 Agent 都只通过 [`Session::run`] 执行 [`commands::registry`]
//! 里登记的命令，走同一套校验。每条编辑命令是一个事务：要么全部生效并记入
//! 撤销历史，要么文档保持原样。

pub mod commands;
mod error;
mod focus;
mod history;
mod ids;
mod preferences;
mod store;
use preferences::Preferences;

pub use commands::{Args, CommandSpec, Effect, ParamKind, ParamSpec};
pub use error::CommandError;
pub use mm_format_xmind::{Access, Diagnostic, Generation};

use history::{History, Txn};
use ids::IdSource;
use mm_format_xmind::{DEFAULT_STRUCTURE, Opened, Package, root_topic_extra, sheet_extra};
use mm_model::{Document, Op, Sheet, Topic, TopicKey};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 临时界面状态，独立于文档和撤销栈。
pub struct ViewState {
    pub raster: mm_export::RasterOptions,
    pub pdf: mm_export::PdfOptions,
    branch: Option<TopicKey>,
    pub note_filter: String,
    pub format_panel: Option<&'static str>,
    pub outliner: bool,
    pub navigation: Option<&'static str>,
    pub minimized: bool,
    pub maximized: bool,
    pub full_screen: bool,
    /// 专注时保存进入前的全屏状态。
    pub zen: Option<bool>,
    pub pitch: Option<commands::Pitch>,
    pub zen_style: &'static str,
    pub zen_keys: bool,
    pub zen_popup: Option<&'static str>,
    pub zen_timer: bool,
    focus: focus::FocusClock,
    pub status_bar: bool,
    pub beginner_mode: bool,
    pub overview: bool,
    pub smart_guideline: bool,
    pub sheet_bar: bool,
}
impl ViewState {
    pub fn focus_seconds(&self) -> u64 {
        self.focus.seconds()
    }
}
impl Default for ViewState {
    fn default() -> Self {
        Self {
            branch: None,
            raster: Default::default(),
            pdf: Default::default(),
            note_filter: String::new(),
            format_panel: Some("style"),
            outliner: false,
            navigation: None,
            minimized: false,
            maximized: false,
            full_screen: false,
            zen: None,
            pitch: None,
            zen_style: "original",
            zen_keys: false,
            zen_popup: None,
            zen_timer: true,
            focus: focus::FocusClock::default(),
            status_bar: true,
            beginner_mode: false,
            overview: false,
            smart_guideline: true,
            sheet_bar: true,
        }
    }
}

// 快照保留原主题键，只在快照内部用于恢复父子关系。
struct TopicClipboard {
    source: Arc<()>,
    external: HashSet<String>,
    roots: Vec<TopicKey>,
    nodes: Vec<(TopicKey, Topic)>,
}

struct SheetClipboard {
    sheet: Sheet,
    topics: TopicClipboard,
}

pub struct Session {
    // 只有活动页持有其他会话，按标签顺序存放，跳过自身位置。
    inactive: Vec<Session>,
    active: usize,
    // 未手动切换时，仅多页显示。显隐选择属于整个窗口。
    tab_bar: Option<bool>,
    recent: Vec<String>,
    prefs: Preferences,
    document_token: Arc<()>,
    sheet_clipboard: Option<Arc<SheetClipboard>>,
    topic_clipboard: Option<Arc<TopicClipboard>>,
    marker_clipboard: Option<String>,
    style_clipboard: Option<serde_json::Map<String, Value>>,
    toolbar_text: bool,
    view: ViewState,
    zoom: f64,
    doc: Document,
    package: Package,
    /// 文件内容无法识别时为 `false`：文档是空的，只能原样另存。
    readable: bool,
    diagnostics: Vec<Diagnostic>,
    path: Option<PathBuf>,
    history: History,
    saved_state: u64,
    ids: IdSource,
    txn: Option<Txn>,
}

impl Session {
    /// 新建一个只有中心主题的文档。
    pub fn blank() -> Self {
        Self::blank_with(IdSource::from_clock())
    }

    /// 同 [`Session::blank`]，但生成的 ID 由种子决定，供测试使用。
    pub fn blank_seeded(seed: u64) -> Self {
        Self::blank_with(IdSource::seeded(seed))
    }

    fn blank_with(mut ids: IdSource) -> Self {
        let mut doc = Document::new();
        // 空文档里不可能有 ID 冲突；万一失败，得到的是没有画布的文档，命令会如实报错。
        if let Ok(sheet) = new_sheet(&mut doc, &mut ids, "画布 1".into()) {
            let _ = doc.push_sheet(sheet);
        }
        Self {
            view: ViewState::default(),
            zoom: 1.0,
            doc,
            package: Package::blank(),
            readable: true,
            diagnostics: Vec::new(),
            path: None,
            history: History::default(),
            saved_state: 0,
            ids,
            txn: None,
            inactive: Vec::new(),
            active: 0,
            tab_bar: None,
            recent: Vec::new(),
            prefs: Preferences::default(),
            toolbar_text: false,
            document_token: Arc::new(()),
            sheet_clipboard: None,
            topic_clipboard: None,
            marker_clipboard: None,
            style_clipboard: None,
        }
    }

    fn remember_recent(&mut self, path: &Path) {
        if let Some(s) = path.to_str() {
            self.recent.retain(|p| p != s);
            self.recent.insert(0, s.to_string());
            if self.recent.len() > 20 {
                self.recent.truncate(20);
            }
        }
    }
    pub fn open(path: &Path) -> Result<Self, CommandError> {
        let mut session = Self::from_bytes(std::fs::read(path)?)?;
        session.remember_recent(path);
        session.path = Some(path.to_path_buf());
        Ok(session)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, CommandError> {
        let Opened {
            package,
            document,
            diagnostics,
        } = mm_format_xmind::open(bytes)?;
        Ok(Self {
            readable: document.is_some(),
            view: ViewState::default(),
            zoom: 1.0,
            doc: document.unwrap_or_default(),
            package,
            diagnostics,
            path: None,
            history: History::default(),
            saved_state: 0,
            ids: IdSource::from_clock(),
            txn: None,
            inactive: Vec::new(),
            active: 0,
            tab_bar: None,
            recent: Vec::new(),
            prefs: Preferences::default(),
            toolbar_text: false,
            document_token: Arc::new(()),
            sheet_clipboard: None,
            topic_clipboard: None,
            marker_clipboard: None,
            style_clipboard: None,
        })
    }

    /// 让之后生成的 ID 可复现，供测试使用。
    pub fn reseed(&mut self, seed: u64) {
        self.ids = IdSource::seeded(seed);
    }

    /// 同步窗口手势产生的比例，连续命令之间保留双精度计算结果。
    pub fn sync_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() && self.zoom as f32 != zoom {
            self.zoom = f64::from(zoom).clamp(0.1, 4.0);
        }
    }

    pub fn sync_maximized(&mut self, value: bool) {
        self.view.maximized = value;
    }
    /// 同步系统窗口状态，不写入文档。
    pub fn sync_full_screen(&mut self, enabled: bool) {
        self.view.full_screen = enabled;
    }

    /// 系统从任务栏或程序坞恢复窗口后也要更新状态。
    pub fn sync_minimized(&mut self, minimized: bool) {
        self.view.minimized = minimized;
        for inactive in &mut self.inactive {
            inactive.view.minimized = minimized;
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom as f32
    }

    pub fn view(&self) -> &ViewState {
        &self.view
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    pub fn access(&self) -> &Access {
        self.package.access()
    }

    pub fn generation(&self) -> Generation {
        self.package.generation()
    }

    pub fn package(&self) -> &Package {
        &self.package
    }

    pub fn is_readable(&self) -> bool {
        self.readable
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn branch_root(&self, page: usize) -> Option<TopicKey> {
        let key = self.view.branch?;
        if self.doc().is_live(key) && self.doc().sheet_of(key) == Some(page) {
            Some(key)
        } else {
            None
        }
    }
    pub fn is_dirty(&self) -> bool {
        self.history.state() != self.saved_state
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// 执行一条登记过的命令。
    pub fn run(&mut self, id: &str, args: &Args) -> Result<Value, CommandError> {
        self.run_with_layout(id, args, None)
    }

    /// 窗口可传入当前文档版本的布局，用实际量字结果执行对齐。校验、回滚和历史共用。
    pub fn run_with_layout(
        &mut self,
        id: &str,
        args: &Args,
        layout: Option<&mm_layout::SheetLayout>,
    ) -> Result<Value, CommandError> {
        let spec =
            commands::find(id).ok_or_else(|| CommandError::UnknownCommand(id.to_string()))?;
        spec.check_args(args)?;
        if self.view.zen.is_some()
            && matches!(
                id,
                "view.fullScreen" | "view.outliner" | "view.switchMapOutliner"
            )
        {
            return Err(CommandError::BadArgs("请先退出专注模式".into()));
        }
        if spec.effect != Effect::Edit {
            return (spec.run)(self, args);
        }
        if let Access::ReadOnly(reason) = self.package.access() {
            return Err(CommandError::ReadOnly(reason.clone()));
        }
        // 剪切写入快照后，事务结束时的引用检查仍可能拒绝删除。
        let previous_marker = self.marker_clipboard.clone();
        let previous_clipboard = self.topic_clipboard.clone();
        self.txn = Some(Txn::default());
        let result = match (layout, commands::alignment::mode(id)) {
            (Some(layout), _) if id == "map.balance" => {
                commands::structure::balance_in(self, args, Some(layout))
            }
            (Some(layout), Some(mode)) => {
                commands::alignment::align(self, args, Some(layout), mode)
            }
            _ => (spec.run)(self, args),
        };
        let txn = self.txn.take().unwrap_or_default();
        let result = result.and_then(|value| {
            commands::clipboard::check_removed(self, &txn.backward)?;
            Ok(value)
        });
        match result {
            Ok(value) => {
                if !txn.forward.is_empty() {
                    self.history.push(spec.title, txn);
                }
                Ok(value)
            }
            Err(error) => {
                self.marker_clipboard = previous_marker;
                self.topic_clipboard = previous_clipboard;
                for op in txn.backward.into_iter().rev() {
                    self.doc
                        .apply(op)
                        .map_err(|e| CommandError::Internal(format!("回滚失败：{e}")))?;
                }
                Err(error)
            }
        }
    }

    // ---- 以下供命令实现使用 ----

    /// 在当前事务里应用一个操作。
    pub(crate) fn apply(&mut self, op: Op) -> Result<(), CommandError> {
        if self.txn.is_none() {
            return Err(CommandError::Internal("在事务之外修改文档".into()));
        }
        let inverse = self.doc.apply(op.clone())?;
        if let Some(txn) = self.txn.as_mut() {
            txn.forward.push(op);
            txn.backward.push(inverse);
        }
        Ok(())
    }

    /// 分配一个还没接入文档的新主题。
    pub(crate) fn new_topic(&mut self, title: String) -> Result<(TopicKey, String), CommandError> {
        let id = self.ids.next(&self.doc);
        let key = self.doc.create(Topic::new(id.clone(), Some(title)))?;
        Ok((key, id))
    }

    /// 分配一个还没接入文档的主题，ID 由本会话生成（`topic.id` 会被覆盖）。
    /// 之后用 [`Session::link_detached`] 搭成树，再用操作接入文档。导入时使用。
    pub(crate) fn new_detached(&mut self, mut topic: Topic) -> Result<TopicKey, CommandError> {
        topic.id = self.ids.next(&self.doc);
        Ok(self.doc.create(topic)?)
    }

    /// 把一个还没接入的主题挂到另一个还没接入的主题下，排在最后。
    pub(crate) fn link_detached(
        &mut self,
        parent: TopicKey,
        child: TopicKey,
    ) -> Result<(), CommandError> {
        Ok(self.doc.link(parent, mm_model::Slot::Attached, child)?)
    }

    /// 生成一个文档里没用过的 ID，给样式对象这类不是主题的东西用。
    pub(crate) fn fresh_id(&mut self) -> String {
        self.ids.next(&self.doc)
    }

    /// 把 `root` 这棵子树复制成一棵还没接入文档的新树，返回新树的根。之后用
    /// [`Op::Attach`] 接入。
    ///
    /// - 每个主题换新 ID；子树内部互相引用的 ID（概要的 `topicId`、`xmind:#` 主题链接
    ///   等）改成对应的新 ID，指向子树外的引用保持不变。原版复制粘贴时也会改写被
    ///   复制范围内的 `xmind:#` 目标（docs/format/02 §11.1）。
    /// - 主题自身样式 `style.id` 换新，避免两个样式对象同 ID（未经原版确认）。
    /// - 子树里有子项顺序被锁定的主题（外框、概要、看不懂的子项）时拒绝：
    ///   这些数据里还有本软件不认识的 ID，复制后会重复。
    pub(crate) fn copy_subtree(&mut self, root: TopicKey) -> Result<TopicKey, CommandError> {
        let originals: Vec<TopicKey> = self.doc.walk(root).collect();
        let mut renamed: HashMap<String, String> = HashMap::new();
        let mut chosen: HashSet<String> = HashSet::new();
        for &key in &originals {
            let topic = self
                .doc
                .topic(key)
                .ok_or(mm_model::ModelError::NoSuchTopic)?;
            if topic.order_locked {
                return Err(CommandError::BadArgs(format!(
                    "主题 {} 带有外框、概要或无法识别的子项，暂不支持复制",
                    topic.id
                )));
            }
            let old = topic.id.clone();
            let new = loop {
                let candidate = self.ids.next(&self.doc);
                if chosen.insert(candidate.clone()) {
                    break candidate;
                }
            };
            renamed.insert(old, new);
        }

        let mut copies: HashMap<TopicKey, TopicKey> = HashMap::new();
        for &key in &originals {
            let topic = self
                .doc
                .topic(key)
                .ok_or(mm_model::ModelError::NoSuchTopic)?;
            let id = renamed.get(&topic.id).cloned().unwrap_or_default();
            let mut copy = Topic::new(id, topic.title.clone());
            let (parent, slot) = (topic.parent(), topic.slot().clone());
            copy_properties(topic, &mut copy, &renamed, &mut self.ids, &self.doc);
            let new_key = self.doc.create(copy)?;
            copies.insert(key, new_key);
            if key != root {
                let parent = parent
                    .and_then(|p| copies.get(&p).copied())
                    .ok_or_else(|| CommandError::Internal("复制时找不到父主题".into()))?;
                self.doc.link(parent, slot, new_key)?;
            }
        }
        copies
            .get(&root)
            .copied()
            .ok_or_else(|| CommandError::Internal("复制结果为空".into()))
    }

    pub(crate) fn new_sheet(&mut self, title: String) -> Result<Sheet, CommandError> {
        Ok(new_sheet(&mut self.doc, &mut self.ids, title)?)
    }

    pub(crate) fn undo(&mut self) -> Result<&'static str, CommandError> {
        let entry = self.history.undo.pop().ok_or(CommandError::NothingToUndo)?;
        for op in entry.txn.backward.iter().rev() {
            self.doc
                .apply(op.clone())
                .map_err(|e| CommandError::Internal(format!("撤销失败：{e}")))?;
        }
        let label = entry.label;
        self.history.redo.push(entry);
        Ok(label)
    }

    pub(crate) fn redo(&mut self) -> Result<&'static str, CommandError> {
        let entry = self.history.redo.pop().ok_or(CommandError::NothingToRedo)?;
        for op in &entry.txn.forward {
            self.doc
                .apply(op.clone())
                .map_err(|e| CommandError::Internal(format!("重做失败：{e}")))?;
        }
        let label = entry.label;
        self.history.undo.push(entry);
        Ok(label)
    }

    /// 返回当前激活标签的零基下标。
    pub fn tab_index(&self) -> usize {
        self.active
    }

    pub fn tabs(&self) -> impl Iterator<Item = &Session> {
        let (left, right) = self.inactive.split_at(self.active);
        left.iter().chain(std::iter::once(self)).chain(right.iter())
    }

    pub fn tab_bar_visible(&self) -> bool {
        self.tab_bar.unwrap_or(!self.inactive.is_empty())
    }

    /// 工具栏的文字显示跟随窗口，切换文档时保留。
    pub fn toolbar_text(&self) -> bool {
        self.toolbar_text
    }

    /// 仅窗口内共享，不读写系统剪贴板。空样式同样可以粘贴。
    pub fn has_copied_style(&self) -> bool {
        self.style_clipboard.is_some()
    }

    pub fn has_marker_clipboard(&self) -> bool {
        self.marker_clipboard.is_some()
    }
    pub fn has_copied_sheet(&self) -> bool {
        self.sheet_clipboard.is_some()
    }

    pub fn has_copied_topics(&self) -> bool {
        self.topic_clipboard.is_some()
    }

    fn inherit_window_settings(&mut self, mut next: Session) -> Session {
        next.view.maximized = self.view.maximized;
        next.view.zen = self.view.zen.take();
        next.view.zen_style = self.view.zen_style;
        next.view.zen_keys = std::mem::take(&mut self.view.zen_keys);
        next.view.zen_popup = self.view.zen_popup.take();
        next.view.zen_timer = self.view.zen_timer;
        next.view.focus = std::mem::take(&mut self.view.focus);
        next.view.full_screen = self.view.full_screen;
        if next.view.zen.is_some() {
            next.view.outliner = false;
        }
        next.view.minimized = self.view.minimized;
        next.recent = std::mem::take(&mut self.recent);
        next.prefs = self.prefs.clone();
        next.tab_bar = self.tab_bar;
        next.sheet_clipboard = self.sheet_clipboard.take();
        next.topic_clipboard = self.topic_clipboard.take();
        next.marker_clipboard = self.marker_clipboard.take();
        next.style_clipboard = self.style_clipboard.take();
        next.toolbar_text = self.toolbar_text;
        next
    }

    fn take_tabs(&mut self, next: Session) -> Vec<Session> {
        let mut inactive = std::mem::take(&mut self.inactive);
        let old_active = std::mem::take(&mut self.active);
        let next = self.inherit_window_settings(next);
        inactive.insert(old_active, std::mem::replace(self, next));
        inactive
    }

    pub(crate) fn add_tab(&mut self) {
        let tabs = self.take_tabs(Session::blank());
        self.active = tabs.len();
        self.inactive = tabs;
        self.apply_default_zoom();
    }

    pub(crate) fn activate_tab(&mut self, index: usize) -> Result<(), CommandError> {
        if index > self.inactive.len() {
            return Err(CommandError::BadArgs(format!("标签页索引越界: {}", index)));
        }
        if index == self.active {
            return Ok(());
        }
        let target = if index > self.active {
            self.inactive.remove(index - 1)
        } else {
            self.inactive.remove(index)
        };
        if index < self.active {
            self.active -= 1;
        }
        self.inactive = self.take_tabs(target);
        self.active = index;
        Ok(())
    }
    /// 仅替换当前文档内容，保留标签结构不变。
    pub(crate) fn replace_with(&mut self, other: Session) {
        let old_inactive = std::mem::take(&mut self.inactive);
        let old_active = self.active;
        *self = self.inherit_window_settings(other);
        self.inactive = old_inactive;
        self.apply_default_zoom();
        self.active = old_active;
    }

    /// 保存窗口里所有「有保存位置且有修改」的标签页，返回各页的编号、路径和是否写盘。
    ///
    /// 供 CLI 的 `--save` 使用；`file.save` 仍然只保存当前页。有未命名（没有保存位置）
    /// 的脏页时整次拒绝并报出是第几页：不能静默跳过它，也不能只保存一部分。
    pub fn save_dirty_tabs(&mut self) -> Result<Vec<SavedTab>, CommandError> {
        let mut untitled = Vec::new();
        for (index, tab) in self.tabs().enumerate() {
            if tab.is_dirty() && tab.path().is_none() {
                untitled.push(index + 1);
            }
        }
        if !untitled.is_empty() {
            let pages: Vec<String> = untitled.iter().map(usize::to_string).collect();
            return Err(CommandError::BadArgs(format!(
                "第 {} 个标签页有未保存的修改，但没有保存位置；请先用 file.saveAs 指定路径（不会保存任何标签页）",
                pages.join("、")
            )));
        }
        let targets: Vec<(usize, PathBuf)> = self
            .tabs()
            .enumerate()
            .filter(|(_, tab)| tab.is_dirty())
            .filter_map(|(index, tab)| tab.path().map(|path| (index, path.to_path_buf())))
            .collect();
        let mut saved = Vec::with_capacity(targets.len());
        for (index, path) in targets {
            let tab = self
                .tab_mut(index)
                .ok_or_else(|| CommandError::Internal(format!("标签页编号 {index} 越界")))?;
            let written = tab.save_to(&path, true)?;
            saved.push(SavedTab {
                index,
                path,
                written,
            });
        }
        Ok(saved)
    }

    /// 按窗口里的标签页编号取可变引用（0 是第一个标签）。
    fn tab_mut(&mut self, index: usize) -> Option<&mut Session> {
        if index == self.active {
            Some(self)
        } else if index < self.active {
            self.inactive.get_mut(index)
        } else {
            self.inactive.get_mut(index - 1)
        }
    }

    /// 保存到 `path`。返回是否真的写了磁盘。
    ///
    /// - 没有改动的文档原样写回打开时的字节。
    /// - 有改动时先在内存里写出、重新读回并与当前文档比较，一致才落盘。
    /// - 目标就是当前文件时，先确认它没有被别的程序改过。
    pub(crate) fn save_to(&mut self, path: &Path, overwrite: bool) -> Result<bool, CommandError> {
        let same_file = self.path.as_deref() == Some(path);
        match std::fs::read(path) {
            Ok(on_disk) if same_file => {
                if Some(on_disk.as_slice()) != self.package.source() {
                    return Err(CommandError::Conflict(path.display().to_string()));
                }
                if !self.is_dirty() {
                    return Ok(false);
                }
            }
            Ok(_) if !overwrite => {
                return Err(CommandError::BadArgs(format!(
                    "{} 已存在；确认覆盖请加 overwrite: true",
                    path.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }

        if let (false, Some(source)) = (self.is_dirty(), self.package.source()) {
            store::write_atomic(path, source)?;
        } else {
            let bytes = self.package.write(&self.doc)?;
            let reopened = mm_format_xmind::open(bytes.clone())?;
            if !reopened
                .document
                .as_ref()
                .is_some_and(|d| d.content_eq(&self.doc))
            {
                return Err(CommandError::VerifyFailed);
            }
            store::write_atomic(path, &bytes)?;
            self.package = reopened.package;
        }
        self.remember_recent(path);
        self.path = Some(path.to_path_buf());
        self.saved_state = self.history.state();
        Ok(true)
    }
}

fn copy_properties(
    topic: &Topic,
    copy: &mut Topic,
    renamed: &HashMap<String, String>,
    ids: &mut IdSource,
    doc: &Document,
) {
    copy.folded = topic.folded;
    copy.structure = topic.structure.clone();
    copy.extra = topic.extra.clone();

    rename_references(&mut copy.extra, renamed);
    if let Some(Value::Object(style)) = copy.extra.get_mut("style")
        && style.get("id").is_some_and(Value::is_string)
    {
        style.insert("id".into(), Value::String(ids.next(doc)));
    }
}

/// 把主题附加数据里**真正的主题 ID 引用**换成新 ID。只认文档写明含义的字段：
/// - `href`：`xmind:#<旧 ID>` 主题链接（docs/format/02 §11.1）；
/// - `summaries[].topicId`：概要主题的 id（§6）；
/// - `extensions[provider = "org.xmind.ui.task"].content.dependencies[].id`：
///   前置任务的主题 id（§13.1）。
///
/// notes 正文、labels、未知字段等普通字符串就算正好等于旧 ID 也不动。
fn rename_references(extra: &mut mm_model::Extra, renamed: &HashMap<String, String>) {
    if let Some(Value::String(href)) = extra.get_mut("href")
        && let Some(new) = href.strip_prefix("xmind:#").and_then(|id| renamed.get(id))
    {
        *href = format!("xmind:#{new}");
    }
    if let Some(Value::Array(summaries)) = extra.get_mut("summaries") {
        for summary in summaries {
            if let Some(summary) = summary.as_object_mut() {
                rename_plain_id(summary.get_mut("topicId"), renamed);
            }
        }
    }
    if let Some(Value::Array(extensions)) = extra.get_mut("extensions") {
        for extension in extensions {
            let Some(extension) = extension.as_object_mut() else {
                continue;
            };
            if extension.get("provider").and_then(Value::as_str) != Some("org.xmind.ui.task") {
                continue;
            }
            let Some(dependencies) = extension
                .get_mut("content")
                .and_then(|content| content.get_mut("dependencies"))
                .and_then(Value::as_array_mut)
            else {
                continue;
            };
            for dependency in dependencies {
                if let Some(dependency) = dependency.as_object_mut() {
                    rename_plain_id(dependency.get_mut("id"), renamed);
                }
            }
        }
    }
}

/// `slot` 里是纯字符串 ID 时按 `renamed` 换成新 ID；不是已知旧 ID 就不动。
fn rename_plain_id(slot: Option<&mut Value>, renamed: &HashMap<String, String>) {
    if let Some(Value::String(text)) = slot
        && let Some(new) = renamed.get(text.as_str())
    {
        *text = new.clone();
    }
}

fn new_sheet(
    doc: &mut Document,
    ids: &mut IdSource,
    title: String,
) -> Result<Sheet, mm_model::ModelError> {
    let mut root = Topic::new(ids.next(doc), Some("中心主题".into()));
    root.structure = Some(DEFAULT_STRUCTURE.into());
    root.extra = root_topic_extra();
    let root = doc.create(root)?;
    Ok(Sheet {
        id: ids.next(doc),
        title: Some(title),
        root,
        extra: sheet_extra(),
    })
}

/// [`Session::save_dirty_tabs`] 保存的一个标签页。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTab {
    pub index: usize,
    pub path: PathBuf,
    pub written: bool,
}

pub struct NoteRow<'a> {
    pub sheet: usize,
    pub topic: &'a Topic,
    pub content: Option<&'a str>,
}
impl Session {
    /// 在所有画布上检索纯文本。没有纯文本的富文本笔记仍列出所属主题。
    pub fn note_rows(&self) -> Vec<NoteRow<'_>> {
        let needle = self.view.note_filter.to_lowercase();
        let mut rows = Vec::new();
        for (sheet, page) in self.doc.sheets().iter().enumerate() {
            for key in self.doc.walk(page.root) {
                let Some(topic) = self.doc.topic(key) else {
                    continue;
                };
                let Some(note) = topic.extra.get("notes") else {
                    continue;
                };
                let content = note.pointer("/plain/content").and_then(Value::as_str);
                if needle.is_empty() || content.is_some_and(|s| s.to_lowercase().contains(&needle))
                {
                    rows.push(NoteRow {
                        sheet,
                        topic,
                        content,
                    });
                }
            }
        }
        rows
    }
}

impl Session {
    /// 按画布、主题顺序列出每个标记或标签的出处。
    pub fn tag_rows(&self) -> Vec<(usize, &Topic, &'static str, &str)> {
        let mut rows = Vec::new();
        for (sheet, page) in self.doc.sheets().iter().enumerate() {
            for key in self.doc.walk(page.root) {
                let Some(topic) = self.doc.topic(key) else {
                    continue;
                };
                for field in ["markers", "labels"] {
                    let Some(values) = topic.extra.get(field).and_then(Value::as_array) else {
                        continue;
                    };
                    for value in values {
                        let tag = if field == "markers" {
                            value.get("markerId").and_then(Value::as_str)
                        } else {
                            value.as_str()
                        };
                        if let Some(tag) = tag {
                            rows.push((sheet, topic, field, tag));
                        }
                    }
                }
            }
        }
        rows
    }
}

impl Session {
    /// 关闭已确认可丢弃的当前页。没有其他页时由桌面处理窗口关闭，保留会话。
    pub fn confirm_close_tab(&mut self) -> bool {
        if self.inactive.is_empty() {
            return false;
        }
        let mut rest = std::mem::take(&mut self.inactive);
        let next = self.active.min(rest.len() - 1);
        *self = self.inherit_window_settings(rest.remove(next));
        self.active = next;
        self.inactive = rest;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rename_references_only_touches_known_id_fields() {
        let mut extra = mm_model::Extra::new();
        extra.insert("href".into(), json!("xmind:#a"));
        extra.insert("labels".into(), json!(["a"]));
        extra.insert("notes".into(), json!({"plain": {"content": "a"}}));
        extra.insert(
            "summaries".into(),
            json!([{"id": "s", "topicId": "a", "range": "(0,0)"}]),
        );
        extra.insert(
            "extensions".into(),
            json!([
                {"provider": "org.xmind.ui.task", "content": {"status": "todo",
                    "dependencies": [{"type": "FS", "id": "a"}]}},
                {"provider": "org.xmind.ui.other", "content": {"id": "a"}}
            ]),
        );
        extra.insert("custom".into(), json!({"topicId": "a"}));
        let mut renamed = HashMap::new();
        renamed.insert("a".to_string(), "new".to_string());
        rename_references(&mut extra, &renamed);
        assert_eq!(extra["href"], json!("xmind:#new"));
        assert_eq!(extra["summaries"][0]["topicId"], json!("new"));
        assert_eq!(
            extra["extensions"][0]["content"]["dependencies"][0]["id"],
            json!("new")
        );
        assert_eq!(extra["labels"], json!(["a"]));
        assert_eq!(extra["notes"]["plain"]["content"], json!("a"));
        assert_eq!(extra["extensions"][1]["content"]["id"], json!("a"));
        assert_eq!(extra["custom"]["topicId"], json!("a"));
    }
}
