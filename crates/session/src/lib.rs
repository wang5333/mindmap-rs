//! 编辑会话：一个打开的文档，加上命令、事务、撤销重做和安全保存。
//!
//! 界面、命令行和 Agent 都只通过 [`Session::run`] 执行 [`commands::registry`]
//! 里登记的命令，走同一套校验。每条编辑命令是一个事务：要么全部生效并记入
//! 撤销历史，要么文档保持原样。

mod ai_provider;
pub(crate) mod cloud_store;
pub(crate) mod collab_store;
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

use history::{History, ReviewStatus, Txn, TxnOrigin};
use ids::IdSource;
use mm_format_xmind::{DEFAULT_STRUCTURE, Opened, Package, root_topic_extra, sheet_extra};
use mm_model::{Document, Op, Sheet, Topic, TopicKey};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 临时界面状态，独立于文档和撤销栈。
pub struct ViewState {
    /// 最近一次「选择」命令写入的可操作画布选区，供桌面联动高亮与后续命令使用。
    pub canvas_selection: Option<CanvasSelection>,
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
    pub pitch_options: commands::PitchOptions,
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
    pub gantt_open: bool,
    pub gantt_columns: Vec<&'static str>,
}
impl ViewState {
    pub fn focus_seconds(&self) -> u64 {
        self.focus.seconds()
    }
}

/// 可操作画布选区（P1 #154/#156）：主题 ID 可直接喂给接受多选的命令；
/// `objects` 携带选中的对象级 ID（外框选区为外框 ID，方程选区为主题自身 ID）。
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasSelection {
    /// 选区种类，例如 `boundaries`、`equations`。
    pub kind: String,
    /// 画布零基序号。
    pub sheet: usize,
    /// 按文档序去重后的主题 ID，可直接传给接受 TopicSelection 的命令。
    pub topics: Vec<String>,
    /// 选中的对象 ID（与返回结果中对象数组的 id 一一对应）。
    pub objects: Vec<String>,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            canvas_selection: None,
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
            pitch_options: commands::PitchOptions::default(),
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
            gantt_open: false,
            gantt_columns: vec!["title", "start", "due", "duration", "progress", "assignees"],
        }
    }
}

// 快照保留原主题键，只在快照内部用于恢复父子关系。
// 拷贝时捕获 `xap:` 资源的真实字节（跨文档粘贴时迁移进目标包）；
// 包内缺失的资源条目录入 missing，粘贴时明确报错而不是静默丢引用。
struct TopicClipboard {
    source: Arc<()>,
    external: HashSet<String>,
    roots: Vec<TopicKey>,
    nodes: Vec<(TopicKey, Topic)>,
    resources: HashMap<String, Vec<u8>>,
    missing: Vec<String>,
}

struct SheetClipboard {
    sheet: Sheet,
    topics: TopicClipboard,
}

struct EphemeralDir(PathBuf);

impl Drop for EphemeralDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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
    agent_origin: bool,
    encryption_password: Option<String>,
    encryption_hint: Option<String>,
    encryption_removed: bool,
    pub(crate) file_cache: Vec<commands::file_ops::CacheEntry>,
    pub(crate) version_history: Vec<commands::file_ops::VersionEntry>,
    pub(crate) custom_themes: Vec<Value>,
    ephemeral_cloud_dir: Option<Arc<EphemeralDir>>,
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
            agent_origin: false,
            encryption_password: None,
            encryption_hint: None,
            encryption_removed: false,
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
            file_cache: Vec::new(),
            version_history: Vec::new(),
            custom_themes: Vec::new(),
            ephemeral_cloud_dir: None,
        }
    }

    fn remember_recent(&mut self, path: &Path) {
        if let Some(s) = path.to_str() {
            self.recent.retain(|p| p != s);
            self.recent.insert(0, s.to_string());
            if self.recent.len() > 20 {
                self.recent.truncate(20);
            }
            self.persist_recent_if_configured();
        }
    }

    pub(crate) fn persist_recent_if_configured(&self) {
        // 最近打开列表必须跨重启保留：只用持久化目录，绝不写会话级临时目录（P1 #22）。
        if let Some(dir) = cloud_store::persistent_store_dir(self) {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(bytes) = serde_json::to_vec_pretty(&self.recent) {
                let _ = store::write_atomic(&dir.join("recent.json"), &bytes);
            }
        }
    }

    pub(crate) fn load_persisted_recent(&mut self, explicit_dir: Option<&str>) -> Vec<String> {
        let dir = explicit_dir
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| cloud_store::persistent_store_dir(self));
        if let Some(d) = dir
            && let Ok(bytes) = std::fs::read(d.join("recent.json"))
            && let Ok(disk_list) = serde_json::from_slice::<Vec<String>>(&bytes)
        {
            for p in disk_list {
                if !self.recent.contains(&p) {
                    self.recent.push(p);
                }
            }
            if self.recent.len() > 20 {
                self.recent.truncate(20);
            }
        }
        self.recent.clone()
    }
    pub fn open(path: &Path) -> Result<Self, CommandError> {
        let mut session = Self::from_bytes(std::fs::read(path)?)?;
        session.remember_recent(path);
        session.path = Some(path.to_path_buf());
        Ok(session)
    }

    /// 使用密码打开并解密受密码保护的 `.xmind` 文件。
    pub fn open_with_password(path: &Path, password: &str) -> Result<Self, CommandError> {
        let mut session = Self::from_bytes_with_password(std::fs::read(path)?, password)?;
        session.remember_recent(path);
        session.path = Some(path.to_path_buf());
        Ok(session)
    }

    pub fn from_bytes_with_password(bytes: Vec<u8>, password: &str) -> Result<Self, CommandError> {
        let Opened {
            package,
            document,
            diagnostics,
        } = mm_format_xmind::open_with_password(bytes, password)?;
        let is_enc = package.is_encrypted();
        let hint = package.password_hint().map(str::to_string);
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
            agent_origin: false,
            encryption_password: is_enc.then(|| password.to_string()),
            encryption_hint: hint,
            encryption_removed: false,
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
            file_cache: Vec::new(),
            version_history: Vec::new(),
            custom_themes: Vec::new(),
            ephemeral_cloud_dir: None,
        })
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
            agent_origin: false,
            encryption_password: None,
            encryption_hint: None,
            encryption_removed: false,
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
            file_cache: Vec::new(),
            version_history: Vec::new(),
            custom_themes: Vec::new(),
            ephemeral_cloud_dir: None,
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

    /// 设置当前会话后续编辑命令是否记作 AI 智能体来源（供窗口 Agent 桥接使用）。
    pub fn set_agent_origin(&mut self, enabled: bool) {
        self.agent_origin = enabled;
    }

    /// 以 AI 智能体身份执行一条登记过的命令：产生的文档修改会被标记为智能体事务，
    /// 供 `ai.agent.review` 按事务标识预览、确认或安全撤回。
    pub fn run_as_agent(&mut self, id: &str, args: &Args) -> Result<Value, CommandError> {
        self.run_internal(id, args, None, TxnOrigin::Ai)
    }

    /// 窗口可传入当前文档版本的布局，用实际量字结果执行对齐。校验、回滚和历史共用。
    pub fn run_with_layout(
        &mut self,
        id: &str,
        args: &Args,
        layout: Option<&mm_layout::SheetLayout>,
    ) -> Result<Value, CommandError> {
        self.run_internal(id, args, layout, TxnOrigin::User)
    }

    fn run_internal(
        &mut self,
        id: &str,
        args: &Args,
        layout: Option<&mm_layout::SheetLayout>,
        caller_origin: TxnOrigin,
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
        // 智能体讨论模式（仅对话）在执行层硬拒绝一切 AI 发起的写入，
        // 覆盖 `ai.*` 命令与外部 Agent 桥接（run_as_agent / agent_origin）两条路径。
        if caller_origin == TxnOrigin::Ai || self.agent_origin || spec.id.starts_with("ai.") {
            commands::cloud_ai_ext::reject_if_discussion_mode(self)?;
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
        // 专区 autoFitContent 持续重算（P1 #208）：命令成功且事务内已有修改时，
        // 把 autoFit 专区的几何适配并入同一事务，撤销时与成员修改原子还原。
        // 失败不升级：重算只是布局几何刷新，排版临时失败不应拖垮原命令。
        if result.is_ok() {
            commands::autofit_continuous_pass(self, id);
        }
        let txn = self.txn.take().unwrap_or_default();
        let result = result.and_then(|value| {
            commands::clipboard::check_removed(self, &txn.backward)?;
            Ok(value)
        });
        match result {
            Ok(value) => {
                if !txn.forward.is_empty() {
                    let origin = if caller_origin == TxnOrigin::Ai
                        || self.agent_origin
                        || spec.id.starts_with("ai.")
                    {
                        TxnOrigin::Ai
                    } else {
                        TxnOrigin::User
                    };
                    self.history.push(spec.id, spec.title, origin, txn);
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

    /// 在独立临时会话上运行一个内部事务闭包（供 `tools.dataMasking` 输出独立脱敏文件使用）。
    pub(crate) fn run_in_txn<F>(&mut self, f: F) -> Result<(), CommandError>
    where
        F: FnOnce(&mut Self) -> Result<(), CommandError>,
    {
        self.txn = Some(Txn::default());
        let res = f(self);
        let txn = self.txn.take().unwrap_or_default();
        match res {
            Ok(()) => {
                if !txn.forward.is_empty() {
                    self.history
                        .push("internal.txn", "内部事务", TxnOrigin::User, txn);
                }
                Ok(())
            }
            Err(err) => {
                for op in txn.backward.into_iter().rev() {
                    self.doc
                        .apply(op)
                        .map_err(|e| CommandError::Internal(format!("回滚失败：{e}")))?;
                }
                Err(err)
            }
        }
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

    /// 将附件、图片或音频字节暂存到当前 `.xmind` 文件包，返回 `(条目路径, xap:URI)`。
    pub(crate) fn stage_resource(
        &mut self,
        bytes: Vec<u8>,
        hint_name: Option<&str>,
    ) -> (String, String) {
        self.package.stage_resource(bytes, hint_name)
    }

    /// 显式按条目路径暂存包内资源（供 `file.repairOpen` 恢复受损包内完好资源使用）。
    pub(crate) fn stage_package_entry(
        &mut self,
        entry_path: String,
        bytes: Vec<u8>,
    ) -> Result<(), CommandError> {
        self.package.stage_entry(entry_path, bytes)?;
        Ok(())
    }

    pub(crate) fn set_encryption_credentials(
        &mut self,
        password: Option<String>,
        hint: Option<String>,
    ) {
        self.encryption_password = password;
        self.encryption_hint = hint;
        self.encryption_removed = false;
    }

    pub(crate) fn mark_encryption_removed(&mut self, removed: bool) {
        self.encryption_removed = removed;
    }

    pub(crate) fn encryption_password(&self) -> Option<&str> {
        self.encryption_password.as_deref()
    }

    /// 显式设置持久化云端仓库目录（供 CLI / 桌面端持久化云端数据与版本历史）。
    pub fn set_cloud_store_root(&mut self, dir: PathBuf) -> Result<(), CommandError> {
        let s = dir.display().to_string();
        let _ = cloud_store::resolve_store_dir(self, Some(&s))?;
        Ok(())
    }

    pub(crate) fn ephemeral_cloud_dir(&self) -> Option<&Path> {
        self.ephemeral_cloud_dir.as_deref().map(|d| d.0.as_path())
    }

    pub(crate) fn ensure_ephemeral_cloud_dir(&mut self) -> PathBuf {
        if let Some(existing) = &self.ephemeral_cloud_dir {
            return existing.0.clone();
        }
        let dir = cloud_store::alloc_ephemeral_dir();
        self.ephemeral_cloud_dir = Some(Arc::new(EphemeralDir(dir.clone())));
        dir
    }

    pub(crate) fn mark_saved_clean(&mut self) {
        self.saved_state = self.history.state();
    }

    pub(crate) fn set_path_for_restore(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    pub(crate) fn doc_mut_for_merge(&mut self) -> &mut Document {
        &mut self.doc
    }

    /// 判断当前文档状态是否应以真实加密格式保存，并返回 `(明文口令, 可选提示)`。
    /// 与撤销/重做联动：若 `file.setPassword` 被撤销则自动返回 `None`，重做后自动恢复。
    pub(crate) fn active_encryption(&self) -> Option<(String, Option<String>)> {
        let doc_pw_ext = self
            .doc
            .sheets()
            .first()
            .and_then(|s| s.extra.get("extensions"))
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter().find(|e| {
                    e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.password")
                })
            });
        let doc_hint = doc_pw_ext
            .and_then(|e| e.pointer("/content/hint"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let should_encrypt =
            doc_pw_ext.is_some() || (self.package.is_encrypted() && !self.encryption_removed);
        if !should_encrypt {
            return None;
        }
        let pw = self.encryption_password.as_ref()?.clone();
        let hint = doc_hint.or_else(|| self.encryption_hint.clone());
        Some((pw, hint))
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

    pub(crate) fn doc_state(&self) -> u64 {
        self.history.state()
    }

    /// 列出当前文档撤销栈中可追溯的智能体事务，并标注是否可安全撤回。
    pub(crate) fn ai_review_entries(&self) -> Vec<AiTxnSummary> {
        self.history
            .undo
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.origin == TxnOrigin::Ai)
            .map(|(pos, entry)| {
                let blockers: Vec<&'static str> = self.history.undo[pos + 1..]
                    .iter()
                    .map(|e| e.label)
                    .collect();
                let can_revert_safely = blockers.is_empty();
                let conflict_reason = if can_revert_safely {
                    None
                } else {
                    Some(format!(
                        "其后已有 {} 项修改（{}），无法安全撤回",
                        blockers.len(),
                        blockers.join("、")
                    ))
                };
                AiTxnSummary {
                    txn_id: entry.txn_id(),
                    serial: entry.serial(),
                    command_id: entry.command_id,
                    label: entry.label,
                    status: entry.review.as_str(),
                    base_state: entry.base_state,
                    op_count: entry.txn.forward.len(),
                    can_revert_safely,
                    conflict_reason,
                }
            })
            .collect()
    }

    /// 确认一条智能体事务（指定 `txn_id` 时必须存在且为 AI 事务；省略时确认最新未确认项）。
    pub(crate) fn accept_ai_txn(
        &mut self,
        txn_id: Option<&str>,
    ) -> Result<Option<AiTxnSummary>, CommandError> {
        let target_pos = if let Some(raw) = txn_id {
            let serial = parse_ai_txn_serial(raw)?;
            let pos = self
                .history
                .undo
                .iter()
                .position(|e| e.serial() == serial)
                .ok_or_else(|| {
                    CommandError::ReviewConflict(format!("当前文档中未找到智能体事务 {raw}"))
                })?;
            let entry = &self.history.undo[pos];
            if entry.origin != TxnOrigin::Ai {
                return Err(CommandError::ReviewConflict(format!(
                    "事务 {raw} 属于人工编辑「{}」，不能作为智能体改动确认",
                    entry.label
                )));
            }
            Some(pos)
        } else {
            self.history
                .undo
                .iter()
                .rposition(|e| e.origin == TxnOrigin::Ai && e.review == ReviewStatus::Pending)
        };

        let Some(pos) = target_pos else {
            return Ok(None);
        };
        self.history.undo[pos].review = ReviewStatus::Accepted;
        let len = self.history.undo.len();
        let entry = &self.history.undo[pos];
        let blockers: Vec<&'static str> = self.history.undo[pos + 1..]
            .iter()
            .map(|e| e.label)
            .collect();
        let can_revert_safely = pos + 1 == len;
        let conflict_reason = if can_revert_safely {
            None
        } else {
            Some(format!(
                "其后已有 {} 项修改（{}），无法安全撤回",
                blockers.len(),
                blockers.join("、")
            ))
        };
        Ok(Some(AiTxnSummary {
            txn_id: entry.txn_id(),
            serial: entry.serial(),
            command_id: entry.command_id,
            label: entry.label,
            status: entry.review.as_str(),
            base_state: entry.base_state,
            op_count: entry.txn.forward.len(),
            can_revert_safely,
            conflict_reason,
        }))
    }

    /// 仅当目标 AI 事务位于当前文档撤销栈顶且无版本冲突时执行撤回，绝不误伤人工编辑。
    pub(crate) fn revert_ai_txn(
        &mut self,
        txn_id: Option<&str>,
        expected_state: Option<u64>,
    ) -> Result<AiTxnSummary, CommandError> {
        let current_state = self.history.state();
        if let Some(expected) = expected_state
            && current_state != expected
        {
            return Err(CommandError::ReviewConflict(format!(
                "文档版本已变化（期望 {expected}，当前 {current_state}），已拒绝撤回"
            )));
        }

        let len = self.history.undo.len();
        let pos = if let Some(raw) = txn_id {
            let serial = parse_ai_txn_serial(raw)?;
            let pos = self
                .history
                .undo
                .iter()
                .position(|e| e.serial() == serial)
                .ok_or_else(|| {
                    CommandError::ReviewConflict(format!(
                        "当前文档中不存在可撤回的智能体事务 {raw}（可能已撤销、不属于当前文档或尚未生成）"
                    ))
                })?;
            let entry = &self.history.undo[pos];
            if entry.origin != TxnOrigin::Ai {
                return Err(CommandError::ReviewConflict(format!(
                    "事务 {raw} 属于人工编辑「{}」，不能通过智能体撤回",
                    entry.label
                )));
            }
            pos
        } else {
            let pos = self
                .history
                .undo
                .iter()
                .rposition(|e| e.origin == TxnOrigin::Ai)
                .ok_or_else(|| {
                    CommandError::ReviewConflict("当前文档没有可撤回的智能体改动".into())
                })?;
            let entry = &self.history.undo[pos];
            if pos + 1 == len && entry.review == ReviewStatus::Accepted {
                return Err(CommandError::ReviewConflict(format!(
                    "最近的智能体改动（{}，{}）已确认；如需撤回请显式指定 txnId",
                    entry.txn_id(),
                    entry.label
                )));
            }
            pos
        };

        if pos + 1 != len {
            let entry = &self.history.undo[pos];
            let blockers: Vec<&'static str> = self.history.undo[pos + 1..]
                .iter()
                .map(|e| e.label)
                .collect();
            return Err(CommandError::ReviewConflict(format!(
                "智能体事务 {}（{}）之后已有 {} 项后续修改（{}），无法安全撤回",
                entry.txn_id(),
                entry.label,
                blockers.len(),
                blockers.join("、")
            )));
        }

        let summary = {
            let entry = &self.history.undo[pos];
            AiTxnSummary {
                txn_id: entry.txn_id(),
                serial: entry.serial(),
                command_id: entry.command_id,
                label: entry.label,
                status: "reverted",
                base_state: entry.base_state,
                op_count: entry.txn.forward.len(),
                can_revert_safely: true,
                conflict_reason: None,
            }
        };
        let _ = self.undo()?;
        Ok(summary)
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
        next.file_cache = std::mem::take(&mut self.file_cache);
        next.custom_themes = std::mem::take(&mut self.custom_themes);
        next.ephemeral_cloud_dir = self.ephemeral_cloud_dir.clone();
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
    /// 的脏页、多个脏页指向同一文件、或任一目标发生冲突/写入失败时，整次拒绝并回滚
    /// 已替换的文件，绝不留下「前一页已落盘、后一页失败」的半提交状态。
    pub fn save_dirty_tabs(&mut self) -> Result<Vec<SavedTab>, CommandError> {
        self.save_dirty_tabs_with_hook(|_, _| Ok(()))
    }

    fn save_dirty_tabs_with_hook<F>(
        &mut self,
        mut before_commit: F,
    ) -> Result<Vec<SavedTab>, CommandError>
    where
        F: FnMut(usize, &Path) -> Result<(), CommandError>,
    {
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
        if targets.is_empty() {
            return Ok(Vec::new());
        }

        // 检查是否有多个脏标签指向同一目标文件（按规范路径去重）。
        let mut seen_targets: HashSet<PathBuf> = HashSet::with_capacity(targets.len());
        for (_, path) in &targets {
            let key = canonical_target_key(path);
            if !seen_targets.insert(key) {
                return Err(CommandError::BadArgs(format!(
                    "多个已修改的标签页指向同一文件 {}；请先用 file.saveAs 另存或关闭重复标签页（不会保存任何标签页）",
                    path.display()
                )));
            }
        }

        // 阶段 1：逐页预检冲突、在内存写出并读回核对、暂存到同目录临时文件。
        // 任一页失败时，前面已暂存的 StagedFile 随 Drop 自动清理，不触碰任何目标文件。
        struct PreparedTab {
            index: usize,
            path: PathBuf,
            original: Option<Vec<u8>>,
            expected_source: Option<Vec<u8>>,
            reopened_package: Package,
            staged: store::StagedFile,
        }
        let mut prepared = Vec::with_capacity(targets.len());
        for (index, path) in targets {
            let tab = self
                .tab_mut(index)
                .ok_or_else(|| CommandError::Internal(format!("标签页编号 {index} 越界")))?;
            let original = match std::fs::read(&path) {
                Ok(on_disk) => {
                    if Some(on_disk.as_slice()) != tab.package.source() {
                        return Err(CommandError::Conflict(path.display().to_string()));
                    }
                    Some(on_disk)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            let enc = tab.active_encryption();
            let (bytes, reopened) = match enc.as_ref() {
                Some((pw, hint)) => {
                    let bytes = tab.package.write_encrypted(&tab.doc, pw, hint.as_deref())?;
                    let reopened = mm_format_xmind::open_with_password(bytes.clone(), pw)?;
                    (bytes, reopened)
                }
                None => {
                    let bytes = tab.package.write(&tab.doc)?;
                    let reopened = mm_format_xmind::open(bytes.clone())?;
                    (bytes, reopened)
                }
            };
            if !reopened
                .document
                .as_ref()
                .is_some_and(|d| d.content_eq(&tab.doc))
            {
                return Err(CommandError::VerifyFailed);
            }
            let staged = store::stage(&path, &bytes)?;
            prepared.push(PreparedTab {
                index,
                path,
                original,
                expected_source: tab.package.source().map(ToOwned::to_owned),
                reopened_package: reopened.package,
                staged,
            });
        }

        // 阶段 2：逐页提交；任一页在提交前复检冲突或写盘失败时，回滚前面已替换的文件。
        let mut committed: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::with_capacity(prepared.len());
        let mut finalized: Vec<(usize, PathBuf, Package)> = Vec::with_capacity(prepared.len());
        let mut saved = Vec::with_capacity(prepared.len());
        for (pos, item) in prepared.into_iter().enumerate() {
            let step = (|| -> Result<(), CommandError> {
                before_commit(pos, &item.path)?;
                match std::fs::read(&item.path) {
                    Ok(on_disk) => {
                        if Some(on_disk.as_slice()) != item.expected_source.as_deref() {
                            return Err(CommandError::Conflict(item.path.display().to_string()));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
                item.staged.commit()?;
                Ok(())
            })();
            match step {
                Ok(()) => {
                    committed.push((item.path.clone(), item.original));
                    saved.push(SavedTab {
                        index: item.index,
                        path: item.path.clone(),
                        written: true,
                    });
                    finalized.push((item.index, item.path, item.reopened_package));
                }
                Err(err) => {
                    for (rollback_path, original) in committed.into_iter().rev() {
                        match original {
                            Some(orig_bytes) => {
                                let _ = store::write_atomic(&rollback_path, &orig_bytes);
                            }
                            None => {
                                let _ = std::fs::remove_file(&rollback_path);
                            }
                        }
                    }
                    return Err(err);
                }
            }
        }

        // 阶段 3：全部落盘成功后统一更新内存状态。
        for (index, path, package) in finalized {
            if let Some(tab) = self.tab_mut(index) {
                tab.package = package;
                tab.remember_recent(&path);
                tab.path = Some(path);
                tab.saved_state = tab.history.state();
            }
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

        let enc = self.active_encryption();
        let encryption_changed = enc.is_some() != self.package.is_encrypted();
        if let (false, false, false, Some(source)) = (
            self.is_dirty(),
            self.package.has_staged(),
            encryption_changed,
            self.package.source(),
        ) {
            store::write_atomic(path, source)?;
        } else {
            let (bytes, reopened) = match enc.as_ref() {
                Some((pw, hint)) => {
                    let bytes = self
                        .package
                        .write_encrypted(&self.doc, pw, hint.as_deref())?;
                    let reopened = mm_format_xmind::open_with_password(bytes.clone(), pw)?;
                    (bytes, reopened)
                }
                None => {
                    let bytes = self.package.write(&self.doc)?;
                    let reopened = mm_format_xmind::open(bytes.clone())?;
                    (bytes, reopened)
                }
            };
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

/// 规范化目标路径用于检测多标签重复保存：优先 `canonicalize`，目标尚未创建时规范化父目录再拼文件名。
fn canonical_target_key(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(canon_parent) = std::fs::canonicalize(parent)
    {
        return canon_parent.join(name);
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// 复制主题附加数据并改写已知引用。返回「非主题对象 ID（外框、概要条目）→ 新 ID」表：
/// 关系线端点可以指向外框，画布级复制需要把这些 ID 一并重映射。
fn copy_properties(
    topic: &Topic,
    copy: &mut Topic,
    renamed: &HashMap<String, String>,
    ids: &mut IdSource,
    doc: &Document,
) -> HashMap<String, String> {
    copy.folded = topic.folded;
    copy.structure = topic.structure.clone();
    copy.extra = topic.extra.clone();

    rename_references(&mut copy.extra, renamed);
    if let Some(Value::Object(style)) = copy.extra.get_mut("style")
        && style.get("id").is_some_and(Value::is_string)
    {
        style.insert("id".into(), Value::String(ids.next(doc)));
    }
    // 外框与概要条目的 id 也换新：两份相同 id 的外框重新保存后无法区分，
    // 而关系线端点可以指向外框（docs/format/02 §4）。返回重命名表供画布级引用改写。
    let mut aux_renames = HashMap::new();
    for key in ["boundaries", "summaries"] {
        if let Some(Value::Array(items)) = copy.extra.get_mut(key) {
            for item in items.iter_mut() {
                let Some(obj) = item.as_object_mut() else {
                    continue;
                };
                if let Some(Value::String(old)) = obj.get_mut("id") {
                    let new = ids.next(doc);
                    aux_renames.insert(std::mem::replace(old, new.clone()), new);
                }
            }
        }
    }
    aux_renames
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

/// 智能体事务摘要，供 `ai.agent.review` 预览、确认与撤回使用。
pub(crate) struct AiTxnSummary {
    pub txn_id: String,
    pub serial: u64,
    pub command_id: &'static str,
    pub label: &'static str,
    pub status: &'static str,
    pub base_state: u64,
    pub op_count: usize,
    pub can_revert_safely: bool,
    pub conflict_reason: Option<String>,
}

fn parse_ai_txn_serial(raw: &str) -> Result<u64, CommandError> {
    let trimmed = raw.trim();
    let num = trimmed.strip_prefix("ai-txn-").unwrap_or(trimmed);
    num.parse::<u64>()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| CommandError::BadArgs(format!("无效的事务标识：{raw}")))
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

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mm-save-tabs-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    fn make_saved_file(path: &Path, seed: u64, child_title: Option<&str>) -> String {
        let mut s = Session::blank_seeded(seed);
        let root_id = s
            .doc()
            .topic(s.doc().sheets()[0].root)
            .expect("root")
            .id
            .clone();
        if let Some(title) = child_title {
            let mut args = Args::new();
            args.insert("parent".into(), json!(root_id));
            args.insert("title".into(), json!(title));
            s.run("topic.addChild", &args).expect("addChild");
        }
        let mut save_args = Args::new();
        save_args.insert("path".into(), json!(path.to_str().expect("utf8")));
        s.run("file.saveAs", &save_args).expect("saveAs");
        root_id
    }

    fn topic_titles_on_disk(path: &Path) -> Vec<String> {
        let s = Session::open(path).expect("重新打开磁盘文件");
        let root = s.doc().sheets()[0].root;
        s.doc()
            .walk(root)
            .filter_map(|k| s.doc().topic(k))
            .map(|t| t.title_str().to_string())
            .collect()
    }

    #[test]
    fn save_dirty_tabs_conflict_on_second_tab_does_not_lose_cut_topic() {
        let dir = temp_dir("cross-cut");
        let path_a = dir.join("A.xmind");
        let path_b = dir.join("B.xmind");
        make_saved_file(&path_a, 10, Some("唯一副本"));
        let root_b = make_saved_file(&path_b, 20, None);

        let mut session = Session::open(&path_a).expect("打开 A");
        let child_a = {
            let root = session.doc().sheets()[0].root;
            let child_key = session.doc().topic(root).expect("root").children()[0];
            session.doc().topic(child_key).expect("child").id.clone()
        };

        // 1. 从 A 剪切唯一子主题
        let mut cut_args = Args::new();
        cut_args.insert("topic".into(), json!(child_a));
        session.run("edit.cut", &cut_args).expect("cut");

        // 2. 新建标签页打开 B 并粘贴
        session.run("file.newTab", &Args::new()).expect("newTab");
        let mut open_b = Args::new();
        open_b.insert("path".into(), json!(path_b.to_str().expect("utf8")));
        session.run("file.open", &open_b).expect("open B");
        let mut paste_args = Args::new();
        paste_args.insert("topic".into(), json!(root_b));
        session.run("edit.paste", &paste_args).expect("paste");

        // 3. 模拟外部编辑者先修改并保存了 B
        let mut external = Session::open(&path_b).expect("外部打开 B");
        let mut add_ext = Args::new();
        add_ext.insert("parent".into(), json!(root_b));
        add_ext.insert("title".into(), json!("外部更改"));
        external.run("topic.addChild", &add_ext).expect("外部添加");
        external.run("file.save", &Args::new()).expect("外部保存 B");

        // 4. 自动保存脏标签页必须报 Conflict，且 A 仍保留「唯一副本」，B 仍保留「外部更改」
        let err = session
            .save_dirty_tabs()
            .expect_err("B 发生冲突时整次保存必须失败");
        assert!(
            matches!(err, CommandError::Conflict(_)),
            "预期 Conflict，实际：{err:?}"
        );
        let titles_a = topic_titles_on_disk(&path_a);
        let titles_b = topic_titles_on_disk(&path_b);
        assert!(
            titles_a.iter().any(|t| t == "唯一副本"),
            "冲突发生时 A 不能先落盘删掉唯一副本，实际：{titles_a:?}"
        );
        assert!(
            titles_b.iter().any(|t| t == "外部更改"),
            "冲突发生时不能覆盖 B 的外部更改，实际：{titles_b:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_dirty_tabs_rejects_duplicate_target_paths() {
        let dir = temp_dir("dup-path");
        let path_a = dir.join("A.xmind");
        let root_a = make_saved_file(&path_a, 30, Some("原始内容"));

        let mut session = Session::open(&path_a).expect("标签 1 打开 A");
        let mut add1 = Args::new();
        add1.insert("parent".into(), json!(root_a));
        add1.insert("title".into(), json!("标签1改动"));
        session.run("topic.addChild", &add1).expect("标签1修改");

        session.run("file.newTab", &Args::new()).expect("newTab");
        let mut open_a = Args::new();
        open_a.insert("path".into(), json!(path_a.to_str().expect("utf8")));
        session.run("file.open", &open_a).expect("标签 2 打开 A");
        let mut add2 = Args::new();
        add2.insert("parent".into(), json!(root_a));
        add2.insert("title".into(), json!("标签2改动"));
        session.run("topic.addChild", &add2).expect("标签2修改");

        let err = session
            .save_dirty_tabs()
            .expect_err("两个脏标签指向同一目标文件必须拒绝");
        assert!(
            matches!(err, CommandError::BadArgs(_)),
            "预期 BadArgs，实际：{err:?}"
        );
        let titles_a = topic_titles_on_disk(&path_a);
        assert_eq!(titles_a, vec!["中心主题", "原始内容"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_dirty_tabs_conflict_preserves_files_regardless_of_tab_order() {
        let dir = temp_dir("reverse-order");
        let path_a = dir.join("A.xmind");
        let path_b = dir.join("B.xmind");
        make_saved_file(&path_a, 40, Some("唯一副本"));
        let root_b = make_saved_file(&path_b, 50, None);

        // 先打开 B（标签 0），再新建标签打开 A（标签 1）
        let mut session = Session::open(&path_b).expect("打开 B");
        session.run("file.newTab", &Args::new()).expect("newTab");
        let mut open_a = Args::new();
        open_a.insert("path".into(), json!(path_a.to_str().expect("utf8")));
        session.run("file.open", &open_a).expect("open A");
        let child_a = {
            let root = session.doc().sheets()[0].root;
            let child_key = session.doc().topic(root).expect("root").children()[0];
            session.doc().topic(child_key).expect("child").id.clone()
        };

        // 从 A 剪切并切回标签 0（B）粘贴
        let mut cut_args = Args::new();
        cut_args.insert("topic".into(), json!(child_a));
        session.run("edit.cut", &cut_args).expect("cut");
        let mut switch_b = Args::new();
        switch_b.insert("activateIndex".into(), json!(0));
        session.run("file.newTab", &switch_b).expect("切到 B");
        let mut paste_args = Args::new();
        paste_args.insert("topic".into(), json!(root_b));
        session.run("edit.paste", &paste_args).expect("paste");

        // 模拟外部修改 A（处于第 2 个标签位置）
        let mut external = Session::open(&path_a).expect("外部打开 A");
        let root_a = external
            .doc()
            .topic(external.doc().sheets()[0].root)
            .expect("root")
            .id
            .clone();
        let mut add_ext = Args::new();
        add_ext.insert("parent".into(), json!(root_a));
        add_ext.insert("title".into(), json!("外部改A"));
        external.run("topic.addChild", &add_ext).expect("外部添加");
        external.run("file.save", &Args::new()).expect("外部保存 A");

        let err = session
            .save_dirty_tabs()
            .expect_err("第 2 个标签页 A 冲突时必须整批拒绝");
        assert!(matches!(err, CommandError::Conflict(_)));
        assert!(topic_titles_on_disk(&path_a).iter().any(|t| t == "外部改A"));
        assert!(
            topic_titles_on_disk(&path_a)
                .iter()
                .any(|t| t == "唯一副本")
        );
        assert_eq!(topic_titles_on_disk(&path_b), vec!["中心主题"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_dirty_tabs_rolls_back_first_tab_when_second_tab_fails_mid_write() {
        let dir = temp_dir("mid-write-rollback");
        let path_a = dir.join("A.xmind");
        let path_b = dir.join("B.xmind");
        make_saved_file(&path_a, 60, Some("唯一副本"));
        let root_b = make_saved_file(&path_b, 70, None);

        let mut session = Session::open(&path_a).expect("打开 A");
        let child_a = {
            let root = session.doc().sheets()[0].root;
            let child_key = session.doc().topic(root).expect("root").children()[0];
            session.doc().topic(child_key).expect("child").id.clone()
        };
        let mut cut_args = Args::new();
        cut_args.insert("topic".into(), json!(child_a));
        session.run("edit.cut", &cut_args).expect("cut");
        session.run("file.newTab", &Args::new()).expect("newTab");
        let mut open_b = Args::new();
        open_b.insert("path".into(), json!(path_b.to_str().expect("utf8")));
        session.run("file.open", &open_b).expect("open B");
        let mut paste_args = Args::new();
        paste_args.insert("topic".into(), json!(root_b));
        session.run("edit.paste", &paste_args).expect("paste");

        // 阶段 1 预检均通过；在提交第 2 个标签页（B）之前（此时 A 已替换落盘），
        // 模拟外部进程恰好写入了 B，触发第 2 页提交冲突并回滚 A。
        let path_b_for_hook = path_b.clone();
        let root_b_for_hook = root_b.clone();
        let err = session
            .save_dirty_tabs_with_hook(move |pos, _| {
                if pos == 1 {
                    let mut external = Session::open(&path_b_for_hook).expect("外部打开 B");
                    let mut add_ext = Args::new();
                    add_ext.insert("parent".into(), json!(root_b_for_hook));
                    add_ext.insert("title".into(), json!("中途外部写入"));
                    external.run("topic.addChild", &add_ext).expect("外部添加");
                    external.run("file.save", &Args::new()).expect("外部保存 B");
                }
                Ok(())
            })
            .expect_err("第 2 页中途冲突必须失败并回滚第 1 页");

        assert!(
            matches!(err, CommandError::Conflict(_)),
            "预期 Conflict，实际：{err:?}"
        );
        // 第 1 页 A 必须已回滚，磁盘上仍保留「唯一副本」
        assert!(
            topic_titles_on_disk(&path_a)
                .iter()
                .any(|t| t == "唯一副本"),
            "中途失败后 A 必须回滚恢复唯一副本"
        );
        // 第 2 页 B 的外部更改不能被覆盖
        assert!(
            topic_titles_on_disk(&path_b)
                .iter()
                .any(|t| t == "中途外部写入"),
            "中途失败时不能覆盖 B 的外部写入"
        );
        // 两个标签在内存中仍应保持未保存（dirty）状态
        assert!(session.tabs().all(Session::is_dirty));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
