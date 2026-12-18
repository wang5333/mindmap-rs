//! 命令注册表。
//!
//! 软件能做的每一件事都是这里的一条命令。界面的菜单和快捷键、命令行、Agent
//! 调用的都是同一条命令。`crates/catalog` 里的功能清单按命令 ID 对照这张表，
//! 生成 `docs/parity-checklist.md`。

mod advanced_style;
pub(super) mod alignment;
mod app_ext;
mod art_assets;
mod boundary;
pub(crate) mod clipboard;
mod element_style;
mod elements;
mod equation_typeset;
pub use elements::marker_groups;
// insert.note/note.edit/note.displayAll 已由 notes_ext 模块的富文本与批量实现接管注册；
// elements/sheet_fields 中的原实现保留导出作为迁移期的兼容引用，避免误删。
pub use elements::{edit_note as legacy_edit_note, insert_note as legacy_insert_note};
pub use sheet_fields::notes_display_all as legacy_notes_display_all;
// task.displayInTopic/globalSettings/workingDays 已由 task_ext 模块的原版字段实现接管注册；
// map_format 中的接管前实现保留为兼容引用，供审计与迁移比对。
pub use map_format::{
    legacy_task_display_in_topic, legacy_task_global_settings, legacy_task_working_days,
};
mod edit_ext;
mod export_edit_ext;
mod export_helpers;
mod fields;
pub(crate) mod file_ops;
mod find_replace;
mod gantt;
mod import_ext;
mod link_fetch;
mod link_image;
mod map_format;
mod office;
mod raster;
mod relationship;
mod resources;
mod rich_elements;
pub use resources::{attachment_entry, topic_image_entry};
mod palette;
pub use palette::PALETTES;
mod pdf;
mod pitch;
pub use pitch::{Pitch, PitchOptions};
mod selection;
mod sheet_fields;
pub(super) mod structure;
pub use structure::auto_balance;
// zone.autoFit 持续重算尾钩（P1 #208，供 Session::run_internal 事务收尾调用）。
pub(crate) use zone::autofit_continuous_pass;
mod account_help_ext;
mod ai_account_ext;
mod ai_ops_ext;
pub(crate) mod cloud_ai_ext;
mod cloud_ext;
mod media_elements;
mod notes_ext;
mod prefs_ext;
mod print_ext;
// print.gantt/print.watermark 已按 P1 规格重定向到 print_ext 的新实现，
// share_ext 里的原函数按规则保持不动，遗留为死代码，模块级豁免。
mod share_ext;
mod structure_ext;
mod style;
mod task;
mod task_calc;
mod task_ext;
mod theme_ext;
mod tools_ext;
mod topic_edit;
mod transfer;
mod view_select_ext;
mod window_pref_ext;
mod zone;

use crate::{CommandError, Session, store};
use mm_format_xmind::Access;
use mm_layout::{EstimateMeasurer, Metrics};
use mm_model::{Op, Slot, TopicKey};
use serde_json::{Map, Value, json};
use std::path::Path;

pub type Args = Map<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// 只读取，不改变任何东西。
    Query,
    /// 临时交互状态，不写入文档或撤销历史。
    View,
    /// 修改文档，记入撤销历史。只读文件会拒绝。
    Edit,
    /// 撤销或重做。
    History,
    /// 读写磁盘或更换当前文档。
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    /// 主题 ID。
    Topic,
    /// 单个主题 ID 或一组主题 ID。
    TopicSelection,
    /// 画布 ID，或从 0 开始的序号。
    Sheet,
    Text,
    Bool,
    Number,
    /// 非负整数。
    Index,
    Path,
    /// 任意非 null 的 JSON 值（数组、对象等结构化参数）。
    Json,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    pub name: &'static str,
    pub kind: ParamKind,
    pub required: bool,
    pub doc: &'static str,
}

#[derive(Clone, Copy)]
pub struct CommandSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub effect: Effect,
    pub params: &'static [ParamSpec],
    pub(crate) run: fn(&mut Session, &Args) -> Result<Value, CommandError>,
}

impl CommandSpec {
    /// 多余的参数、缺少的必填参数和类型不对的参数都在执行前拒绝。
    pub(crate) fn check_args(&self, args: &Args) -> Result<(), CommandError> {
        for name in args.keys() {
            if !self.params.iter().any(|p| p.name == name) {
                let known: Vec<&str> = self.params.iter().map(|p| p.name).collect();
                return Err(CommandError::BadArgs(format!(
                    "{} 没有参数 {name}，可用的参数：{}",
                    self.id,
                    known.join("、")
                )));
            }
        }
        for param in self.params {
            let ok = match (args.get(param.name), param.kind) {
                (None, _) => !param.required,
                (Some(Value::String(_)), ParamKind::Topic | ParamKind::Text | ParamKind::Path) => {
                    true
                }
                (Some(Value::String(_)), ParamKind::Sheet | ParamKind::TopicSelection) => true,
                (Some(Value::Array(ids)), ParamKind::TopicSelection) => {
                    !ids.is_empty() && ids.iter().all(Value::is_string)
                }
                (Some(Value::Number(_)), ParamKind::Number) => true,
                (Some(value), ParamKind::Sheet | ParamKind::Index) => value.as_u64().is_some(),
                (Some(Value::Bool(_)), ParamKind::Bool) => true,
                (Some(value), ParamKind::Json) => !value.is_null(),
                _ => false,
            };
            if !ok {
                return Err(CommandError::BadArgs(format!(
                    "{} 的参数 {}（{}）{}",
                    self.id,
                    param.name,
                    param.doc,
                    if args.contains_key(param.name) {
                        "类型不对"
                    } else {
                        "必填"
                    }
                )));
            }
        }
        Ok(())
    }

    /// 给命令行和 Agent 看的说明。
    pub fn describe(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "effect": match self.effect {
                Effect::Query => "query",
                Effect::View => "view",
                Effect::Edit => "edit",
                Effect::History => "history",
                Effect::File => "file",
            },
            "params": self.params.iter().map(|p| json!({
                "name": p.name,
                "kind": match p.kind {
                    ParamKind::Topic => "topic",
                    ParamKind::TopicSelection => "topicSelection",
                    ParamKind::Sheet => "sheet",
                    ParamKind::Text => "text",
                    ParamKind::Bool => "bool",
                    ParamKind::Index => "index",
                    ParamKind::Number => "number",
                    ParamKind::Path => "path",
                    ParamKind::Json => "json",
                },
                "required": p.required,
                "doc": p.doc,
            })).collect::<Vec<_>>(),
        })
    }
}

pub fn registry() -> &'static [CommandSpec] {
    REGISTRY
}

pub fn find(id: &str) -> Option<&'static CommandSpec> {
    REGISTRY.iter().find(|c| c.id == id)
}

const fn req(name: &'static str, kind: ParamKind, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind,
        required: true,
        doc,
    }
}

const fn opt(name: &'static str, kind: ParamKind, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind,
        required: false,
        doc,
    }
}

const TOPIC: ParamSpec = req("topic", ParamKind::Topic, "主题 ID");
const SEARCH_TEXT: ParamSpec = req(
    "text",
    ParamKind::Text,
    "按字面查找的文字，默认不区分大小写",
);
const MATCH_CASE: ParamSpec = opt("caseSensitive", ParamKind::Bool, "区分大小写");
const EXACT: ParamSpec = opt("exact", ParamKind::Bool, "只匹配整个标题或整条笔记");
const NOTES: ParamSpec = opt(
    "includeNotes",
    ParamKind::Bool,
    "同时搜索笔记的纯文本，默认只搜标题。按位置查找和替换时 skippedNotes 表示没有纯文本的笔记数",
);
const SHEET: ParamSpec = opt("sheet", ParamKind::Sheet, "画布 ID 或序号，默认第一张");
const DISCARD: ParamSpec = opt("discardChanges", ParamKind::Bool, "放弃未保存的修改");
const DISCARD_FORMAT: ParamSpec = opt(
    "discardFormatting",
    ParamKind::Bool,
    "笔记带格式时，确认丢掉格式改为纯文本",
);
const ENABLED: ParamSpec = opt("enabled", ParamKind::Bool, "打开还是关闭，不填则切换");
const OVERWRITE: ParamSpec = opt("overwrite", ParamKind::Bool, "目标已存在时覆盖");
/// 导入命令：文件和内容二选一，结果是文档末尾的一张新画布。
const IMPORT_PARAMS: &[ParamSpec] = &[
    opt("path", ParamKind::Path, "要导入的文件，和 text 二选一"),
    opt("text", ParamKind::Text, "要导入的内容本身，和 path 二选一"),
    opt(
        "title",
        ParamKind::Text,
        "新画布的名称，默认取文件自带的标题或文件名",
    ),
];

static REGISTRY: &[CommandSpec] = &[
    CommandSpec {
        id: "select.navigate",
        title: "按方向移动选区，边界停留，返回 sheetIndex、topics 和 focus",
        effect: Effect::Query,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "起点主题 ID。省略时回中心，连接窗口且未指定画布时从当前单选出发",
            ),
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，须与起点同页，无起点时默认当前画布或第一张",
            ),
            req(
                "direction",
                ParamKind::Text,
                "导航方向，取 up/down/left/right 之一",
            ),
        ],
        run: selection::navigate,
    },
    CommandSpec {
        id: "select.extend",
        title: "按方向扩选，保留已有主题。返回 sheetIndex、focus 和可作为下次 topic 的 topics",
        effect: Effect::Query,
        params: &[
            opt(
                "topic",
                ParamKind::TopicSelection,
                "主题 ID 或同一画布上的 ID 数组，末项为起点。省略时从中心开始，连接窗口且未指定画布时沿用当前选区",
            ),
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，须与选区同页，无选区时默认当前画布或第一张",
            ),
            req(
                "direction",
                ParamKind::Text,
                "扩选方向，取 up/down/left/right 之一",
            ),
        ],
        run: selection::extend,
    },
    CommandSpec {
        id: "select.boxSelect",
        title: "框选与矩形有面积交集的可见主题，返回 sheetIndex 和 topics。使用布局坐标，向右向下为正，无窗口时使用估算字宽",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，默认为窗口当前画布或第一张",
            ),
            req("x1", ParamKind::Number, "起点横坐标，允许负数和小数"),
            req("y1", ParamKind::Number, "起点纵坐标"),
            req("x2", ParamKind::Number, "对角横坐标，须与 x1 不同"),
            req("y2", ParamKind::Number, "对角纵坐标，须与 y1 不同"),
        ],
        run: selection::box_select,
    },
    CommandSpec {
        id: "select.floating",
        title: "选中画布内全部自由主题，返回的 topics 不含其普通子主题",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::floating,
    },
    CommandSpec {
        id: "select.summaries",
        title: "选中画布内全部概要主题，返回的 topics 不含其普通子主题",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::summaries,
    },
    CommandSpec {
        id: "select.relationships",
        title: "选中画布内全部联系，按文件顺序返回 relationships 中的联系 ID",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::relationships,
    },
    CommandSpec {
        id: "select.callouts",
        title: "选中画布内全部标注，返回的 topics 不含其普通子主题",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::callouts,
    },
    CommandSpec {
        id: "select.images",
        title: "选中画布中带图片的主题，含贴纸和外链，不含公式渲染图，不读取图片",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::images,
    },
    CommandSpec {
        id: "select.sameLevel",
        title: "选择同级主题，按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[TOPIC],
        run: selection::same_level,
    },
    CommandSpec {
        id: "select.siblings",
        title: "选择并列主题，按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[TOPIC],
        run: selection::siblings,
    },
    CommandSpec {
        id: "select.descendants",
        title: "选择全部后代主题，按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[TOPIC],
        run: selection::descendants,
    },
    CommandSpec {
        id: "select.all",
        title: "全选画布主题（含折叠分支及附属主题），按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::all,
    },
    CommandSpec {
        id: "edit.lineBreak",
        title: "在标题指定字符位置插入换行，可替换选区。窗口编辑中作用于草稿，提交标题后写入文档",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "start",
                ParamKind::Index,
                "从 0 开始的字符偏移，默认末尾，编辑中取光标",
            ),
            opt(
                "end",
                ParamKind::Index,
                "选区结束位置，不含，默认与 start 相同",
            ),
            opt(
                "draft",
                ParamKind::Text,
                "传入草稿时仅返回新草稿和光标位置，不写文档",
            ),
        ],
        run: line_break,
    },
    CommandSpec {
        id: "edit.moveCaretEnd",
        title: "定位整个标题末尾，返回字符偏移，窗口内要求正在编辑该主题",
        effect: Effect::Query,
        params: &[
            TOPIC,
            opt(
                "draft",
                ParamKind::Text,
                "计算用的未提交标题，省略时取当前标题",
            ),
        ],
        run: |s, args| caret_target(s, args, true),
    },
    CommandSpec {
        id: "edit.moveCaretStart",
        title: "定位到整个标题起始，返回字符偏移，窗口内要求正在编辑该主题",
        effect: Effect::Query,
        params: &[TOPIC],
        run: |s, args| caret_target(s, args, false),
    },
    CommandSpec {
        id: "outline.moveToEnd",
        title: "定位大纲标题末尾，返回字符偏移；在大纲窗口中进入编辑",
        effect: Effect::Query,
        params: &[
            TOPIC,
            opt(
                "draft",
                ParamKind::Text,
                "计算用的未提交标题，省略时取当前标题",
            ),
        ],
        run: |s, args| caret_target(s, args, true),
    },
    CommandSpec {
        id: "outline.multiSelectUp",
        title: "大纲多选焦点上移一行，跳过折叠内容，到首行停止。返回选中行 topics、焦点 focus 和画布序号",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "固定起点 ID"),
            opt("focus", ParamKind::Topic, "当前焦点 ID，默认从起点开始"),
        ],
        run: |s, args| selection::outline_extend(s, args, false),
    },
    CommandSpec {
        id: "outline.multiSelectDown",
        title: "大纲多选焦点下移一行，跳过折叠内容，到末行停止。返回选中行 topics、焦点 focus 和画布序号",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "固定起点 ID"),
            opt("focus", ParamKind::Topic, "当前焦点 ID，默认从起点开始"),
        ],
        run: |s, args| selection::outline_extend(s, args, true),
    },
    CommandSpec {
        id: "outline.moveToNextSameLevel",
        title: "跳过子树定位下一个兄弟主题，返回目标 topic 和画布序号。到末尾时报错",
        effect: Effect::Query,
        params: &[TOPIC],
        run: outline_next_sibling,
    },
    CommandSpec {
        id: "outline.quickDelete",
        title: "快速删除大纲行及其子树，返回下一选中主题 ID。优先下一个同级，其次上一个，最后回到父主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: outline_delete,
    },
    CommandSpec {
        id: "outline.createTopic",
        title: "在大纲当前行后新增同级主题，中心主题下追加子主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新标题，不传时自动编号"),
        ],
        run: outline_create,
    },
    CommandSpec {
        id: "outline.exportPrint",
        title: "将大纲导出为可打印的 PDF 文件",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pdf 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: pitch::outline_export_print,
    },
    CommandSpec {
        id: "view.switchMapOutliner",
        title: "在导图与大纲间切换，返回 outliner 指示是否处于大纲模式",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.view.outliner = !s.view.outliner;
            Ok(json!({"outliner":s.view.outliner}))
        },
    },
    CommandSpec {
        id: "view.showBranchOnly",
        title: "仅显示分支",
        effect: Effect::View,
        params: &[opt("topic", ParamKind::Topic, "仅显示该分支，省略恢复全部")],
        run: |s, args| {
            let topic = topic(s, args, "topic")?;
            match topic {
                Some(k) => {
                    let idx = s
                        .doc()
                        .sheet_of(k)
                        .ok_or_else(|| CommandError::BadArgs("主题不在当前文档".into()))?;
                    let id = id_of(s, k);
                    s.view.branch = Some(k);
                    Ok(json!({"sheetIndex": idx, "topic": id}))
                }
                None => {
                    s.view.branch = None;
                    Ok(json!({"topic": null}))
                }
            }
        },
    },
    CommandSpec {
        id: "view.mindMap",
        title: "切换至导图视图，保持当前缩放",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.view.outliner = false;
            Ok(json!({"outliner":false,"zoom":s.zoom}))
        },
    },
    CommandSpec {
        id: "view.outliner",
        title: "进入大纲视图，传 enabled=false 可退出",
        effect: Effect::View,
        params: &[opt(
            "enabled",
            ParamKind::Bool,
            "默认进入大纲，false 返回画布",
        )],
        run: |s, args| {
            s.view.outliner = flag(args, "enabled").unwrap_or(true);
            Ok(json!({"outliner":s.view.outliner}))
        },
    },
    CommandSpec {
        id: "view.markerPanel",
        title: "显示或隐藏右侧标记面板，单选主题后可添加、替换或移除标记",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "marker")),
    },
    CommandSpec {
        id: "view.formatPanel.colorTheme",
        title: "显示或隐藏配色方案面板，保留选区。应用方案请用 map.background 的 palette 参数",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "colorTheme")),
    },
    CommandSpec {
        id: "view.formatPanel.map",
        title: "显示或隐藏当前画布的格式面板，不改变主题选区",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "map")),
    },
    CommandSpec {
        id: "view.formatPanel.style",
        title: "显示或隐藏右侧样式面板，未选主题时显示画布格式",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "style")),
    },
    CommandSpec {
        id: "view.navPanel.markers",
        title: "列出各画布标记和标签，返回类别、内容及所属主题；可切换导航面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let mut result = navigation(s, args, "markers");
            if s.view.navigation == Some("markers") {
                result["items"]=Value::Array(s.tag_rows().iter().map(|(page,topic,kind,value)|json!({"sheet":page,"topic":topic.id,"title":topic.title_str(),"kind":kind,"value":value})).collect());
            }
            Ok(result)
        },
    },
    CommandSpec {
        id: "view.navPanel.notes",
        title: "切换笔记导航，返回各画布匹配的主题与笔记，无纯文本时 content 为空",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt(
                "text",
                ParamKind::Text,
                "笔记正文包含的文字，忽略大小写。空串清除筛选，搜索时传 enabled=true",
            ),
        ],
        run: |s, args| {
            if let Some(filter) = text(args, "text") {
                s.view.note_filter = filter.to_owned();
            }
            let mut result = navigation(s, args, "notes");
            if s.view.navigation == Some("notes") {
                result["items"]=Value::Array(s.note_rows().iter().map(|r|json!({"sheet":r.sheet,"topic":r.topic.id,"title":r.topic.title_str(),"content":r.content})).collect());
            }
            Ok(result)
        },
    },
    CommandSpec {
        id: "view.navPanel.topic",
        title: "显示或隐藏当前画布的树形主题导航",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(navigation(s, args, "topic")),
    },
    CommandSpec {
        id: "file.newTab",
        title: "新建并激活未命名标签页，或指定 activateIndex 切换到已有页",
        effect: Effect::View,
        params: &[opt(
            "activateIndex",
            ParamKind::Index,
            "只激活已有标签页，不新建。序号从 0 开始，见 doc.stats 的 tabs",
        )],
        run: |s, args| {
            if let Some(i) = index(args, "activateIndex") {
                s.activate_tab(i)?;
            } else {
                s.add_tab();
            }
            Ok(tab_info(s))
        },
    },
    CommandSpec {
        id: "window.list",
        title: "列出窗口内所有文件的序号、名称和修改状态，可切换到指定文件",
        effect: Effect::View,
        params: &[opt(
            "activateIndex",
            ParamKind::Index,
            "激活的标签页序号，从 0 开始，省略则显示列表",
        )],
        run: |s, args| {
            if let Some(i) = index(args, "activateIndex") {
                s.activate_tab(i)?;
            }
            let files: Vec<Value> = s
                .tabs()
                .enumerate()
                .map(|(i, t)| {
                    let title: String = t
                        .path()
                        .and_then(|p| p.file_name())
                        .map_or("未命名".into(), |n| n.to_string_lossy().into());
                    json!({"index": i, "title": title, "dirty": t.is_dirty()})
                })
                .collect();
            Ok(json!({"active": s.tab_index(), "files": files}))
        },
    },
    CommandSpec {
        id: "window.prevTab",
        title: "切换到上一个标签页，首页回到末页，单页不变",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let count = s.tabs().count();
            let index = if s.tab_index() == 0 {
                count - 1
            } else {
                s.tab_index() - 1
            };
            s.activate_tab(index)?;
            Ok(tab_info(s))
        },
    },
    CommandSpec {
        id: "window.nextTab",
        title: "切换到下一个标签页，末页回到首页，单页不变",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let index = (s.tab_index() + 1) % s.tabs().count();
            s.activate_tab(index)?;
            Ok(tab_info(s))
        },
    },
    CommandSpec {
        id: "file.closeWindow",
        title: "关闭当前页（末页请求关闭窗口，无窗口保留末页，未保存的修改需用户确认）",
        effect: Effect::View,
        params: &[],
        run: |s: &mut Session, _args: &Args| -> Result<Value, CommandError> {
            let dirty = s.is_dirty();
            let closed = !dirty && s.confirm_close_tab();
            Ok(json!({
                "needsConfirmation": dirty,
                "tabClosed": closed,
                "windowCloseRequested": false,
                "active": s.tab_index()
            }))
        },
    },
    CommandSpec {
        id: "app.preferences",
        title: "显示当前设置，桌面打开设置",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            Ok(json!({
                "appearance": s.appearance(),
                "floatingToolbar": s.floating_toolbar_mode(),
                "defaultZoom": s.default_zoom(),
                "guideline": s.always_guideline(),
                "addTopicButton": s.add_topic_button(),
            }))
        },
    },
    CommandSpec {
        id: "tools.keyAssist",
        title: "打开快捷键助手，按页搜索清单中的 Mac 默认键位，connected 表示对应命令已接通",
        effect: Effect::View,
        params: &[
            opt("page", ParamKind::Text, "导图、大纲或演说，默认导图"),
            opt("query", ParamKind::Text, "搜索名称、命令或键位"),
        ],
        run: |_, args| {
            let page = match text(args, "page") {
                Some(p @ ("导图" | "大纲" | "演说")) => p,
                Some(other) => return Err(CommandError::BadArgs(format!("非法页: {other}"))),
                None => "导图",
            };
            let query = text(args, "query").unwrap_or("");
            let ql = query.to_lowercase();
            let mut items = Vec::new();
            for item in mm_catalog::items() {
                if item.shortcut.is_empty() {
                    continue;
                }
                let ip = if item.group == "大纲" {
                    "大纲"
                } else if item.group == "演说" {
                    "演说"
                } else {
                    "导图"
                };
                if ip != page {
                    continue;
                }
                if !ql.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        item.id, item.title, item.english, item.shortcut
                    )
                    .to_lowercase();
                    if !hay.contains(&ql) {
                        continue;
                    }
                }
                let connected = find(mm_catalog::command_for(item.id)).is_some();
                items.push(json!({"id": item.id, "title": item.title, "shortcut": item.shortcut, "connected": connected}));
            }
            Ok(json!({"page": page, "query": query, "items": items}))
        },
    },
    CommandSpec {
        id: "app.about",
        title: "关于 Mindmap，返回名称、版本、操作系统和处理器架构",
        effect: Effect::Query,
        params: &[],
        run: |_, _| {
            Ok(json!({
                "name": "Mindmap",
                "version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            }))
        },
    },
    CommandSpec {
        id: "app.quit",
        title: "请求退出连接的应用，有未保存的修改时由用户确认。无窗口时仅检查是否需要确认",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            Ok(
                json!({"needsConfirmation": s.tabs().any(Session::is_dirty), "quitRequested": false}),
            )
        },
    },
    CommandSpec {
        id: "window.zoom",
        title: "切换本进程编辑窗口最大化或还原，全部标签共享，导图比例不变",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let flag = flag(args, "enabled");
            s.view.maximized = flag.unwrap_or(!s.view.maximized);
            Ok(json!({"enabled": s.view.maximized}))
        },
    },
    CommandSpec {
        id: "window.bringAllFront",
        title: "恢复并前置本进程全部文件共用的编辑窗口，无窗口时仅更新内部状态",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.sync_minimized(false);
            Ok(json!({"minimized": false, "tabs": s.tabs().count()}))
        },
    },
    CommandSpec {
        id: "window.minimizeAll",
        title: "最小化本进程全部文件共用的编辑窗口，返回标签数。无窗口时记录目标状态",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.sync_minimized(true);
            Ok(json!({"minimized": true, "tabs": s.tabs().count()}))
        },
    },
    CommandSpec {
        id: "window.minimize",
        title: "最小化当前窗口，无窗口时仅记录目标状态",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.sync_minimized(true);
            Ok(json!({"minimized": s.view.minimized}))
        },
    },
    CommandSpec {
        id: "pitch.present",
        title: "按画布普通主题的先序快照启动全屏演说，enabled=false 结束演说",
        effect: Effect::View,
        params: &[SHEET, ENABLED],
        run: |s, args| {
            if flag(args, "enabled") == Some(false) {
                s.view.pitch = None;
                return Ok(json!({"enabled":false}));
            }
            Pitch::start(s, args, true)
        },
    },
    CommandSpec {
        id: "pitch.presentWindowed",
        title: "按画布普通主题的先序快照启动独立窗口演说",
        effect: Effect::View,
        params: &[SHEET],
        run: |s, args| Pitch::start(s, args, false),
    },
    CommandSpec {
        id: "pitch.next",
        title: "演说前进一页，末页停留",
        effect: Effect::View,
        params: &[],
        run: |s: &mut Session, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            let last = pitch.slides.len().saturating_sub(1);
            if pitch.index < last {
                pitch.index += 1;
            }
            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.prev",
        title: "演说后退一页，首页停留",
        effect: Effect::View,
        params: &[],
        run: |s: &mut Session, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            pitch.index = pitch.index.saturating_sub(1);
            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.exit",
        title: "退出演说",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let exited = s.view.pitch.take().is_some();
            Ok(json!({"exited": exited}))
        },
    },
    CommandSpec {
        id: "pitch.showShortcuts",
        title: "在演说窗口切换快捷键提示并返回按键列表",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            let enabled = flag(args, "enabled").unwrap_or(!pitch.shortcuts);
            pitch.shortcuts = enabled;
            Ok(json!({"enabled": pitch.shortcuts, "items": pitch_keys()}))
        },
    },
    CommandSpec {
        id: "pitch.skipBranch",
        title: "演说跳过当前主题及其后代，无后续分支时停留",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            let cur_depth = pitch.slides[pitch.index].depth;
            let start = pitch.index + 1;
            for i in start..pitch.slides.len() {
                if pitch.slides[i].depth <= cur_depth {
                    pitch.index = i;
                    break;
                }
            }
            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.backParent",
        title: "演说返回当前主题的父页，根页停留",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            if let Some(parent) = pitch.slides[pitch.index].parent {
                pitch.index = parent;
            }

            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.toggleAnimation",
        title: "切换本次演说的翻页淡入动效，默认关闭",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            pitch.animation = flag(args, "enabled").unwrap_or(!pitch.animation);
            Ok(json!({"enabled": pitch.animation}))
        },
    },
    CommandSpec {
        id: "pitch.theme",
        title: "设置演说模式主题风格（auto/classic/minimal/dark/light/vibrant/academic）",
        effect: Effect::View,
        params: &[req("theme", ParamKind::Text, "主题名称")],
        run: pitch::theme,
    },
    CommandSpec {
        id: "pitch.aspectRatio",
        title: "设置演说模式画幅比例（auto/16:9/4:3/9:16/1:1）",
        effect: Effect::View,
        params: &[req("ratio", ParamKind::Text, "画幅比例")],
        run: pitch::aspect_ratio,
    },
    CommandSpec {
        id: "pitch.topicSlide",
        title: "控制指定非中心主题是否参与演说幻灯片生成，省略 enabled 则切换",
        effect: Effect::View,
        params: &[TOPIC, ENABLED],
        run: pitch::topic_slide,
    },
    CommandSpec {
        id: "pitch.imagePosition",
        title: "设置演说幻灯片图片位置（auto/left/right/top/bottom/background），省略 topic 设全局默认",
        effect: Effect::View,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选主题 ID；省略时设默认图片位置",
            ),
            req("position", ParamKind::Text, "图片位置"),
        ],
        run: pitch::image_position,
    },
    CommandSpec {
        id: "pitch.listSlide",
        title: "设置演说列表页样式（auto/bullet/numbered/card/grid/timeline），省略 topic 设全局默认",
        effect: Effect::View,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选主题 ID；省略时设默认列表样式",
            ),
            req("style", ParamKind::Text, "列表样式"),
        ],
        run: pitch::list_slide,
    },
    CommandSpec {
        id: "pitch.delivery",
        title: "设置演说展示节奏（allAtOnce/byBranch/byTopic）",
        effect: Effect::View,
        params: &[req("mode", ParamKind::Text, "展示节奏模式")],
        run: pitch::delivery,
    },
    CommandSpec {
        id: "pitch.layout",
        title: "设置演说页面布局（auto/title/split/list/gallery/focus），省略 topic 设全局默认",
        effect: Effect::View,
        params: &[
            opt("topic", ParamKind::Topic, "可选主题 ID；省略时设默认布局"),
            req("layout", ParamKind::Text, "页面布局"),
        ],
        run: pitch::layout,
    },
    CommandSpec {
        id: "pitch.summarySlide",
        title: "开启或关闭演说结尾总结页，省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: pitch::summary_slide,
    },
    CommandSpec {
        id: "pitch.branding",
        title: "开启或关闭演说品牌标识，并可选设置自定义标识文字",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("text", ParamKind::Text, "自定义品牌文字，空字符串清除"),
        ],
        run: pitch::branding,
    },
    CommandSpec {
        id: "zen.toggle",
        title: "切换全屏专注编辑，退出时恢复原先的全屏状态",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let entering = flag(args, "enabled").unwrap_or(s.view.zen.is_none());
            if entering {
                if s.view.outliner || s.view.pitch.is_some() {
                    return Err(CommandError::BadArgs(
                        "大纲视图或演说期间不能进入专注模式".to_string(),
                    ));
                }
                if s.view.zen.is_none() {
                    s.view.zen = Some(s.view.full_screen);
                    s.view.focus.start();
                    s.view.full_screen = true;
                }
            } else if let Some(prev) = s.view.zen.take() {
                s.view.full_screen = prev;
                s.view.zen_keys = false;
                s.view.zen_popup = None;
                s.view.focus.stop();
            }
            Ok(json!({
                "enabled": s.view.zen.is_some(),
                "fullScreen": s.view.full_screen,
            }))
        },
    },
    CommandSpec {
        id: "zen.appearance",
        title: "专注外观",
        effect: Effect::View,
        params: &[ParamSpec {
            name: "style",
            kind: ParamKind::Text,
            required: true,
            doc: "专注模式外观风格：original / light / dark / white / black",
        }],
        run: |s, args| {
            let style = match text(args, "style") {
                Some(v) => v,
                None => return Err(CommandError::BadArgs(String::from("缺少 style 参数"))),
            };
            let matched: &'static str = match style {
                "original" => "original",
                "light" => "light",
                "dark" => "dark",
                "white" => "white",
                "black" => "black",
                _ => return Err(CommandError::BadArgs(format!("未知外观风格: {}", style))),
            };
            match s.view.zen {
                Some(_) => {
                    s.view.zen_style = matched;
                    Ok(json!({"style": matched}))
                }
                None => Err(CommandError::BadArgs(String::from("未进入专注模式"))),
            }
        },
    },
    CommandSpec {
        id: "zen.shortcuts",
        title: "显示或隐藏专注快捷键，items 返回动作和本平台键位",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            if s.view.zen.is_none() {
                return Err(CommandError::BadArgs("请先进入专注模式".into()));
            }
            let enabled = flag(args, "enabled").unwrap_or(!s.view.zen_keys);
            s.view.zen_keys = enabled;
            Ok(json!({"enabled": enabled, "items": zen_keys()}))
        },
    },
    CommandSpec {
        id: "zen.timer",
        title: "显示或隐藏计时器，返回本窗口今日专注秒数，隐藏时继续累计",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            if s.view.zen.is_none() {
                return Err(CommandError::BadArgs("请先进入专注模式".into()));
            }
            let enabled = flag(args, "enabled").unwrap_or(!s.view.zen_timer);
            s.view.zen_timer = enabled;
            Ok(json!({"enabled": enabled, "seconds": s.view.focus_seconds()}))
        },
    },
    CommandSpec {
        id: "zen.markerPopover",
        title: "在专注模式切换标记弹层，单选主题后可编辑标记",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| zen_popup(s, args, "marker"),
    },
    CommandSpec {
        id: "zen.stylePopover",
        title: "在专注模式切换样式弹层，单选主题后可编辑格式",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args: &Args| zen_popup(s, args, "style"),
    },
    CommandSpec {
        id: "view.fullScreen",
        title: "全屏视图：无窗口时仅记录目标状态",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            s.view.full_screen = flag(args, "enabled").unwrap_or(!s.view.full_screen);
            Ok(json!({"enabled": s.view.full_screen}))
        },
    },
    CommandSpec {
        id: "view.statusBar",
        title: "显示或隐藏状态栏",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            s.view.status_bar = flag(args, "enabled").unwrap_or(!s.view.status_bar);
            Ok(json!({"enabled":s.view.status_bar}))
        },
    },
    CommandSpec {
        id: "view.toolbarStyle",
        title: "设置当前窗口工具栏样式，切换标签页时保留",
        effect: Effect::View,
        params: &[ParamSpec {
            name: "style",
            kind: ParamKind::Text,
            required: true,
            doc: "工具栏样式：`icons`（仅图标）或 `iconsAndText`（图标加文字）",
        }],
        run: |s, args| {
            let style = match text(args, "style") {
                Some(v @ ("icons" | "iconsAndText")) => v,
                _ => {
                    return Err(CommandError::BadArgs(
                        "style 应为 icons 或 iconsAndText".into(),
                    ));
                }
            };
            s.toolbar_text = style == "iconsAndText";
            Ok(json!({ "style": style }))
        },
    },
    CommandSpec {
        id: "view.beginnerMode",
        title: "显示或隐藏当前标签页的快速入门提示，省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or(!s.view.beginner_mode);
            s.view.beginner_mode = enabled;
            Ok(json!({"enabled": enabled}))
        },
    },
    CommandSpec {
        id: "view.tabBar",
        title: "显示或隐藏整个窗口的标签页栏，省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = match flag(args, "enabled") {
                Some(v) => v,
                None => !s.tab_bar_visible(),
            };
            s.tab_bar = Some(enabled);
            Ok(json!({ "enabled": enabled }))
        },
    },
    CommandSpec {
        id: "view.sheetBar",
        title: "显示或隐藏画布栏",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            s.view.sheet_bar = flag(args, "enabled").unwrap_or(!s.view.sheet_bar);
            Ok(json!({"enabled":s.view.sheet_bar}))
        },
    },
    CommandSpec {
        id: "view.fitMap",
        title: "适应画布，缩放至 10%–400%。连接窗口时不传参数并居中，无窗口时须给视口宽高",
        effect: Effect::View,
        params: &[
            SHEET,
            opt("width", ParamKind::Index, "视口宽度（逻辑像素，须大于 80）"),
            opt(
                "height",
                ParamKind::Index,
                "视口高度（逻辑像素，须大于 80）",
            ),
            opt(
                "contentWidth",
                ParamKind::Index,
                "未缩放内容宽度，与 contentHeight 同传，省略时估算布局",
            ),
            opt(
                "contentHeight",
                ParamKind::Index,
                "未缩放内容高度（逻辑像素）",
            ),
        ],
        run: fit_map,
    },
    CommandSpec {
        id: "view.actualSize",
        title: "以视口中心为基准恢复到 100%",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(set_zoom(s, 1.0)),
    },
    CommandSpec {
        id: "view.zoomScale",
        title: "按整数百分比设置当前视图缩放",
        effect: Effect::View,
        params: &[req(
            "percent",
            ParamKind::Index,
            "百分比 10 至 400，100 表示原始大小",
        )],
        run: |s, args| {
            let Some(percent @ 10..=400) = index(args, "percent") else {
                return Err(CommandError::BadArgs(
                    "缩放比例应在 10% 到 400% 之间".into(),
                ));
            };
            Ok(set_zoom(s, percent as f64 / 100.0))
        },
    },
    CommandSpec {
        id: "view.zoomOut",
        title: "以视口中心缩小至当前的 1/1.2，最低 10%",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(set_zoom(s, s.zoom / 1.2)),
    },
    CommandSpec {
        id: "view.zoomIn",
        title: "以视口中心放大至当前的 1.2 倍，最高 400%",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(set_zoom(s, s.zoom * 1.2)),
    },
    CommandSpec {
        id: "file.new",
        title: "新建",
        effect: Effect::File,
        params: &[DISCARD],
        run: file_new,
    },
    CommandSpec {
        id: "file.open",
        title: "打开",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "文件路径"), DISCARD],
        run: file_open,
    },
    CommandSpec {
        id: "file.openHome",
        title: "打开本地主页（本窗口本次运行，无窗口返回最近文件路径）",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(json!({"paths": s.recent})),
    },
    CommandSpec {
        id: "home.recent",
        title: "最近文件列表，仅本窗口本次运行有效，无窗口时返回路径与栅格",
        effect: Effect::View,
        params: &[opt("grid", ParamKind::Bool, "栅格视图，默认列表")],
        run: |s, args| {
            let grid = args.get("grid").and_then(Value::as_bool).unwrap_or(false);
            Ok(json!({
                "paths": s.recent,
                "grid": grid,
            }))
        },
    },
    CommandSpec {
        id: "home.search",
        title: "按文件名或所在文件夹名搜索本窗口最近记录，返回 paths 和 folders",
        effect: Effect::View,
        params: &[opt("query", ParamKind::Text, "忽略大小写，空列全部文件")],
        run: |s, args| {
            let input = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let query = input.trim().to_lowercase();
            let mut paths: Vec<String> = Vec::new();
            let mut folders: Vec<&str> = Vec::new();
            for entry in &s.recent {
                let p = Path::new(entry);
                let file_name = p
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or_default()
                    .to_lowercase();
                let parent = p.parent().and_then(|d| d.to_str()).unwrap_or_default();
                let dir_name = p
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|f| f.to_str())
                    .unwrap_or_default()
                    .to_lowercase();
                if query.is_empty() || file_name.contains(&query) || dir_name.contains(&query) {
                    paths.push(entry.clone());
                }
                if !query.is_empty() && dir_name.contains(&query) && !folders.contains(&parent) {
                    folders.push(parent);
                }
            }
            Ok(json!({"paths": paths, "folders": folders, "query": input}))
        },
    },
    CommandSpec {
        id: "file.legacyWarning",
        title: "查询是否为旧版 XML 并返回兼容警告",
        effect: Effect::Query,
        params: &[],
        run: |s, _args| {
            if s.generation() == crate::Generation::LegacyXml {
                Ok(json!({
                    "legacy": true,
                    "warning": "旧版 XML 文件只允许原样另存。转换为新版格式后，旧版 8 可能无法打开。"
                }))
            } else {
                Ok(json!({
                    "legacy": false,
                    "warning": null
                }))
            }
        },
    },
    CommandSpec {
        id: "home.openFolder",
        title: "最近文件位置，无窗口时仅返回绝对 path 与 folder，桌面显示位置",
        effect: Effect::View,
        params: &[req("path", ParamKind::Path, "本窗口最近文件原路径")],
        run: |s, args| {
            let raw = text(args, "path").unwrap_or_default();
            let matched = s
                .recent
                .iter()
                .find(|r| r.as_str() == raw)
                .ok_or_else(|| CommandError::BadArgs(format!("路径不在最近记录中，{raw}")))?;
            let abs = std::path::absolute(matched)?;
            if !abs.is_file() {
                return Err(CommandError::BadArgs(format!(
                    "不是文件，{}",
                    abs.display()
                )));
            }
            let folder = abs
                .parent()
                .ok_or_else(|| CommandError::BadArgs(format!("无父目录，{}", abs.display())))?;
            let folder_str = folder.to_str().ok_or_else(|| {
                CommandError::BadArgs(format!("父路径非 UTF-8，{}", folder.display()))
            })?;
            let absolute = abs
                .to_str()
                .ok_or_else(|| CommandError::BadArgs("文件路径无法显示".into()))?;
            Ok(json!({"path": absolute, "folder": folder_str}))
        },
    },
    CommandSpec {
        id: "file.openRecent",
        title: "最近打开文件列表（支持跨重启持久化与失效路径检测清理，最新优先）",
        effect: Effect::Query,
        params: &[
            opt(
                "pruneMissing",
                ParamKind::Bool,
                "true 时自动清理磁盘已不存在的失效路径",
            ),
            opt("storeDir", ParamKind::Path, "可选持久化目录"),
        ],
        run: |s, args| {
            let explicit = text(args, "storeDir");
            let mut list = s.load_persisted_recent(explicit);
            let prune = flag(args, "pruneMissing") == Some(true);
            let mut pruned = 0usize;
            if prune {
                let before = list.len();
                list.retain(|p| Path::new(p).exists());
                pruned = before.saturating_sub(list.len());
                s.recent = list.clone();
                if let Some(dir) = explicit
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(std::path::PathBuf::from)
                    .or_else(|| crate::cloud_store::persistent_store_dir(s))
                {
                    let _ = std::fs::create_dir_all(&dir);
                    if let Ok(bytes) = serde_json::to_vec_pretty(&s.recent) {
                        let _ = store::write_atomic(&dir.join("recent.json"), &bytes);
                    }
                }
            }
            let entries: Vec<Value> = list
                .iter()
                .map(|p| json!({ "path": p, "exists": Path::new(p).exists() }))
                .collect();
            let missing_count = entries
                .iter()
                .filter(|e| e.get("exists").and_then(Value::as_bool) == Some(false))
                .count();
            Ok(json!({
                "paths": list,
                "entries": entries,
                "missingCount": missing_count,
                "prunedCount": pruned,
            }))
        },
    },
    CommandSpec {
        id: "file.clearRecent",
        title: "清空最近打开列表不删文件（同步清空持久化记录）",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let n = s.recent.len();
            s.recent.clear();
            s.persist_recent_if_configured();
            Ok(json!({"cleared": n}))
        },
    },
    CommandSpec {
        id: "file.save",
        title: "保存",
        effect: Effect::File,
        params: &[],
        run: file_save,
    },
    CommandSpec {
        id: "file.saveAs",
        title: "另存为",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), OVERWRITE],
        run: file_save_as,
    },
    CommandSpec {
        id: "file.saveSheetAs",
        title: "画布另存为：把指定单张画布存成新的 .xmind 文件，保留该画布结构与包内资源，不改变当前文档",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xmind 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: file_save_sheet_as,
    },
    CommandSpec {
        id: "file.properties",
        title: "读取文件属性：路径、大小、创建与修改时间、包内作者/创建者、画布数、主题数、字数和字符数",
        effect: Effect::Query,
        params: &[],
        run: file_properties,
    },
    CommandSpec {
        id: "export.saveAttachment",
        title: "把指定主题的包内附件原样另存到本地，不下载外链，不改变导图",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，包含文件名"),
            OVERWRITE,
        ],
        run: resources::save_attachment,
    },
    CommandSpec {
        id: "image.preview",
        title: "预览主题的包内 PNG/JPEG（最多 8 MiB），返回 entry 和 dataUrl，窗口解码最大 4096×4096，不加载外链或公式",
        effect: Effect::Query,
        params: &[TOPIC],
        run: resources::preview,
    },
    CommandSpec {
        id: "export.saveTopicImage",
        title: "将指定主题的包内原图另存到本地，保留原格式，不下载外链，不导出公式预览",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，扩展名应与原图相同"),
            OVERWRITE,
        ],
        run: resources::save_topic_image,
    },
    CommandSpec {
        id: "export.saveEquation",
        title: "将指定主题的包内方程渲染图（isMathJaxImage）原样另存到本地，不下载外链，不导出普通图片",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，扩展名应与原图相同"),
            OVERWRITE,
        ],
        run: resources::save_equation,
    },
    CommandSpec {
        id: "export.saveAudio",
        title: "将指定主题的包内语音备注（org.xmind.ui.audionotes）原样另存到本地，不下载外链，不改变导图",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，包含文件名"),
            OVERWRITE,
        ],
        run: resources::save_audio,
    },
    CommandSpec {
        id: "export.image.scale",
        title: "设置当前文档图片导出的缩放",
        effect: Effect::View,
        params: &[req(
            "scale",
            ParamKind::Index,
            "倍数 1、2、3，默认 1，应用于 PNG 与 JPEG",
        )],
        run: raster::scale,
    },
    CommandSpec {
        id: "export.image.aspectRatio",
        title: "设置当前文档图片导出的长宽比",
        effect: Effect::View,
        params: &[req(
            "aspectRatio",
            ParamKind::Text,
            "auto、1:1、4:3、16:9、3:4 或 9:16，默认 auto",
        )],
        run: raster::aspect,
    },
    CommandSpec {
        id: "export.image.frame",
        title: "设置当前文档图片导出的画框边距",
        effect: Effect::View,
        params: &[req(
            "frame",
            ParamKind::Text,
            "none、small、medium、large 对应每边 0、16、32、64 像素（缩放前），默认 medium",
        )],
        run: raster::frame,
    },
    CommandSpec {
        id: "export.image.background",
        title: "设置当前文档图片导出的背景色",
        effect: Effect::View,
        params: &[req(
            "background",
            ParamKind::Text,
            "使用 #RRGGBB 指定颜色或 auto 跟随画布，默认 auto",
        )],
        run: raster::background,
    },
    CommandSpec {
        id: "export.image.transparent",
        title: "设置当前文档图片导出的透明背景",
        effect: Effect::View,
        params: &[req(
            "transparent",
            ParamKind::Bool,
            "true 隐去 PNG 背景，false 恢复原色（默认），JPEG 仍使用背景色",
        )],
        run: raster::transparent,
    },
    CommandSpec {
        id: "export.image.radius",
        title: "设置图片导出圆角",
        effect: Effect::View,
        params: &[req(
            "radius",
            ParamKind::Index,
            "半径 0 到 128 像素，默认 0。随缩放变化，PNG 角外透明，JPEG 角外白色",
        )],
        run: raster::radius,
    },
    CommandSpec {
        id: "export.image.shadow",
        title: "设置图片导出阴影",
        effect: Effect::View,
        params: &[req(
            "shadow",
            ParamKind::Bool,
            "true 添加向下投影，四边各留 12 像素并随倍率缩放，默认 false",
        )],
        run: raster::shadow,
    },
    CommandSpec {
        id: "export.image.date",
        title: "设置图片导出日期",
        effect: Effect::View,
        params: &[req(
            "date",
            ParamKind::Bool,
            "true 在底部标注导出当天的本地日期 YYYY-MM-DD，默认 false",
        )],
        run: raster::date,
    },
    CommandSpec {
        id: "export.png",
        title: "导出为 PNG：范围由 export.image.content 决定（当前画布/全部画布/选中分支），关系线、外框、概要、标注、编号、画布水印与署名一并渲染",
        effect: Effect::File,
        params: &[
            req(
                "path",
                ParamKind::Path,
                "输出 .png 图片路径；全部画布导出时以此为命名模板",
            ),
            SHEET,
            opt(
                "topic",
                ParamKind::Topic,
                "branch 范围下要导出的分支主题（缺省导出整张当前画布）",
            ),
            OVERWRITE,
        ],
        run: raster::export_png,
    },
    CommandSpec {
        id: "export.jpeg",
        title: "导出为 JPEG：范围由 export.image.content 决定（当前画布/全部画布/选中分支），关系线、外框、概要、标注、编号、画布水印与署名一并渲染",
        effect: Effect::File,
        params: &[
            req(
                "path",
                ParamKind::Path,
                "输出 .jpeg 图片路径；全部画布导出时以此为命名模板",
            ),
            SHEET,
            opt(
                "topic",
                ParamKind::Topic,
                "branch 范围下要导出的分支主题（缺省导出整张当前画布）",
            ),
            OVERWRITE,
        ],
        run: raster::export_jpeg,
    },
    CommandSpec {
        id: "export.pdf",
        title: "导出为 PDF：content 选导图（map，默认）、大纲（outline）或演说（pitch）",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pdf 文件路径"),
            opt(
                "content",
                ParamKind::Text,
                "map 导图（默认）、outline 大纲、pitch 演说三种内容",
            ),
            SHEET,
            OVERWRITE,
        ],
        run: pdf::export_pdf,
    },
    CommandSpec {
        id: "export.pdf.background",
        title: "设置 PDF 导出是否包含画布背景色，false 时使用白底",
        effect: Effect::View,
        params: &[req(
            "enabled",
            ParamKind::Bool,
            "true 画出画布背景色（默认），false 使用白底",
        )],
        run: pdf::background,
    },
    CommandSpec {
        id: "export.pdf.scope",
        title: "设置 PDF 导出的画布范围（current 当前画布 / all 全部画布）和尺寸倍数（1 或 2）",
        effect: Effect::View,
        params: &[
            opt(
                "scope",
                ParamKind::Text,
                "current 只导当前画布（默认），all 导当前文件全部画布",
            ),
            opt("scale", ParamKind::Index, "页面倍数：1（默认）或 2"),
        ],
        run: pdf::scope,
    },
    CommandSpec {
        id: "export.word",
        title: "导出为 Word（.docx）：普通子主题按深度缩进，纯文本备注另起一段",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .docx 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: office::export_word,
    },
    CommandSpec {
        id: "export.excel",
        title: "导出为 Excel（.xlsx）：A 列深度、B 列标题、C 列纯文本备注",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xlsx 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: office::export_excel,
    },
    CommandSpec {
        id: "export.powerpoint",
        title: "导出演说为 PowerPoint（.pptx）：每个普通子主题一页，标题为主题",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pptx 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: office::export_powerpoint,
    },
    CommandSpec {
        id: "file.export.svg",
        title: "导出 SVG：关系线、外框、概要、标注、编号与画布水印一并渲染；画不出的对象条数见 skipped* 字段",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: file_export_svg,
    },
    CommandSpec {
        id: "export.markdown",
        title: "导出 Markdown",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_markdown,
    },
    CommandSpec {
        id: "export.opml",
        title: "导出 OPML",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_opml,
    },
    CommandSpec {
        id: "export.textBundle",
        title: "导出为 TextBundle（.textbundle 目录或 .textpack 压缩包）：text.md 为 Markdown 导出文本",
        effect: Effect::File,
        params: &[
            req(
                "path",
                ParamKind::Path,
                "输出 .textbundle 目录或 .textpack 文件",
            ),
            SHEET,
            OVERWRITE,
        ],
        run: transfer::export_textbundle,
    },
    CommandSpec {
        id: "export.taskExcel",
        title: "导出任务到 Excel（.xlsx）：每行一个带 task 扩展的主题（状态、进度、优先级、开始、截止、时长、负责人）",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xlsx 文件路径"),
            OVERWRITE,
        ],
        run: office::export_task_excel,
    },
    CommandSpec {
        id: "export.taskCalendar",
        title: "导出任务到日历（.ics）：每个带 task 扩展的主题生成一个 RFC 5545 VTODO 条目",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .ics 文件路径"),
            OVERWRITE,
        ],
        run: office::export_task_calendar,
    },
    CommandSpec {
        id: "import.markdown",
        title: "导入 Markdown",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_markdown,
    },
    CommandSpec {
        id: "import.opml",
        title: "导入 OPML",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_opml,
    },
    CommandSpec {
        id: "import.freeMind",
        title: "导入 FreeMind",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_freemind,
    },
    CommandSpec {
        id: "edit.undo",
        title: "撤销",
        effect: Effect::History,
        params: &[],
        run: edit_undo,
    },
    CommandSpec {
        id: "edit.redo",
        title: "重做",
        effect: Effect::History,
        params: &[],
        run: edit_redo,
    },
    CommandSpec {
        id: "edit.goToCentral",
        title: "定位并选中画布的中心主题，返回 sheetIndex 和 rootTopic。连接窗口时默认当前画布",
        effect: Effect::Query,
        params: &[SHEET],
        run: go_to_central,
    },
    CommandSpec {
        id: "edit.findReplace",
        title: "按画布和大纲顺序替换文字，返回命中次数 count 和实际替换次数 replaced。匹配到受保护的富文本时整批拒绝",
        effect: Effect::Edit,
        params: &[
            SEARCH_TEXT,
            req(
                "replacement",
                ParamKind::Text,
                "替换成的文字，可为空。查找文字不能为空",
            ),
            MATCH_CASE,
            EXACT,
            NOTES,
            opt(
                "occurrence",
                ParamKind::Index,
                "替换第几处，从 0 开始，默认第一处。可先用相同条件的 doc.search 定位。返回的 nextOccurrence 从插入文字末尾继续，超出范围时可回到 0",
            ),
            opt(
                "all",
                ParamKind::Bool,
                "替换全部不重叠的匹配，一步撤销。不能同时指定 occurrence",
            ),
        ],
        run: find_replace::replace,
    },
    CommandSpec {
        id: "topic.floatingToolbar",
        title: "打开主题浮动工具栏入口，笔记返回纯文本，保存用 insert.note",
        effect: Effect::View,
        params: &[
            TOPIC,
            req(
                "action",
                ParamKind::Text,
                "style 打开样式面板，marker 打开图标面板，note 编辑纯文本笔记",
            ),
        ],
        run: floating_toolbar,
    },
    CommandSpec {
        id: "topic.addByButton",
        title: "点击加号追加子主题",
        effect: Effect::Edit,
        params: &[req(
            "parent",
            ParamKind::Topic,
            "选中主题的 ID，在其末尾追加默认子主题并展开",
        )],
        run: topic_add_child,
    },
    CommandSpec {
        id: "topic.addChild",
        title: "插入子主题",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            opt(
                "title",
                ParamKind::Text,
                "标题。不给时用默认标题：中心主题下是「分支主题 N」，其余是「细分主题 N」；给空字符串则留空",
            ),
            opt("index", ParamKind::Index, "插入位置，默认排在最后"),
        ],
        run: topic_add_child,
    },
    CommandSpec {
        id: "topic.addSibling",
        title: "插入同级主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "title",
                ParamKind::Text,
                "标题。不给时用默认标题：中心主题下是「分支主题 N」，其余是「细分主题 N」；给空字符串则留空",
            ),
            opt("before", ParamKind::Bool, "插在前面，默认插在后面"),
        ],
        run: topic_add_sibling,
    },
    CommandSpec {
        id: "topic.addSummary",
        title: "插入概要：在主题的普通子主题上新建概要主题并加一条 summaries 项",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("start", ParamKind::Index, "范围起点下标（含），默认 0"),
            opt(
                "end",
                ParamKind::Index,
                "范围终点下标（含），默认最后一个子主题",
            ),
            opt(
                "title",
                ParamKind::Text,
                "概要主题标题，默认「概要」并带 titleUnedited",
            ),
        ],
        run: topic_edit::add_summary,
    },
    CommandSpec {
        id: "topic.richText",
        title: "设置主题标题的富文本分段：每段 text 加 fo:* 文字样式，连起来是标题；空 runs 清除富文本",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "runs",
                ParamKind::Json,
                "数组，每项 {text, 可选 fo:font-weight、fo:font-style、fo:color、fo:text-decoration、fo:font-size、fo:font-family 等字符串样式}；每段文字连起来是新标题；空数组清除富文本",
            ),
        ],
        run: topic_edit::rich_text,
    },
    CommandSpec {
        id: "summary.resize",
        title: "调整概要覆盖的普通子主题范围，起止均包含在内",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "概要主题 ID，可通过 select.summaries 获取",
            ),
            req("start", ParamKind::Index, "起点下标，从 0 开始"),
            req(
                "end",
                ParamKind::Index,
                "终点下标，不能小于起点或超出同级子主题范围",
            ),
        ],
        run: resize_summary,
    },
    CommandSpec {
        id: "boundary.add",
        title: "给普通子主题插入外框，外框记在它的父主题上并覆盖选中的同级主题范围",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "被外框围住的主题 ID，或同一父主题下的一组相邻子主题 ID 数组。不能是中心主题",
        )],
        run: boundary::add,
    },
    CommandSpec {
        id: "boundary.editTitle",
        title: "修改外框的纯文本标题，保留范围和样式，拒绝覆盖富文本",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "外框所在的主题 ID（外框记在父主题上）",
            ),
            req(
                "boundary",
                ParamKind::Text,
                "外框 ID，boundary.add 的返回值",
            ),
            req("title", ParamKind::Text, "新标题"),
        ],
        run: boundary::edit_title,
    },
    CommandSpec {
        id: "boundary.resize",
        title: "调整外框覆盖的普通子主题范围，起止均包含在内",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "外框所在的主题 ID（外框记在父主题上）",
            ),
            req(
                "boundary",
                ParamKind::Text,
                "外框 ID，boundary.add 的返回值",
            ),
            req("start", ParamKind::Index, "起点下标，从 0 开始"),
            req(
                "end",
                ParamKind::Index,
                "终点下标，不能小于起点或超出同级子主题范围",
            ),
        ],
        run: boundary::resize,
    },
    CommandSpec {
        id: "rel.add",
        title: "在两个主题之间插入一条联系（关系线），返回联系 ID",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "恰好两个同一画布上的主题 ID：第一个是起点 end1，第二个是终点 end2",
        )],
        run: relationship::add,
    },
    CommandSpec {
        id: "rel.resetPoints",
        title: "移除联系的自定义控制点，恢复默认连线。仅支持已核实的 x、y 坐标",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
        ],
        run: reset_relationship_points,
    },
    CommandSpec {
        id: "rel.dragControlPoint",
        title: "拖动联系控制点：设置控制点 0 或 1 的相对坐标 {x, y}，保留另一端控制点，拒绝破坏未核实格式",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
            req(
                "point",
                ParamKind::Text,
                "控制点编号：\"0\"（起点端）或 \"1\"（终点端）",
            ),
            req("x", ParamKind::Number, "相对该端锚点的横坐标偏移"),
            req("y", ParamKind::Number, "相对该端锚点的纵坐标偏移"),
        ],
        run: relationship::drag_control_point,
    },
    CommandSpec {
        id: "rel.editTitle",
        title: "修改单条联系的纯文本标题，保留端点和控制点，拒绝覆盖富文本",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
            req("title", ParamKind::Text, "新标题"),
        ],
        run: edit_relationship_title,
    },
    CommandSpec {
        id: "topic.setTitle",
        title: "修改标题",
        effect: Effect::Edit,
        params: &[TOPIC, req("title", ParamKind::Text, "新标题")],
        run: topic_set_title,
    },
    CommandSpec {
        id: "topic.delete",
        title: "删除主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_delete,
    },
    CommandSpec {
        id: "topic.move",
        title: "移动主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "parent",
                ParamKind::Topic,
                "调整父级或顺序时必填。自由主题同时指定 dx 和 dy，不传 parent、before、after 或 index",
            ),
            opt(
                "dx",
                ParamKind::Number,
                "画布直属自由主题水平位移，文档坐标，向右为正",
            ),
            opt(
                "dy",
                ParamKind::Number,
                "画布直属自由主题垂直位移，文档坐标，向下为正",
            ),
            opt("before", ParamKind::Topic, "放在这个同级主题之前"),
            opt("after", ParamKind::Topic, "放在这个同级主题之后"),
            opt(
                "index",
                ParamKind::Index,
                "取走该主题之后、在新父主题下的位置",
            ),
            opt(
                "floating",
                ParamKind::Bool,
                "true 时把普通子主题拖出为画布直属自由主题，必须同时给 x/y 落点坐标；不能与 parent/before/after/index/dx/dy 混用",
            ),
            opt(
                "x",
                ParamKind::Number,
                "floating=true 时的水平落点坐标，文档坐标，绝对值不超过一千万",
            ),
            opt(
                "y",
                ParamKind::Number,
                "floating=true 时的垂直落点坐标，文档坐标，绝对值不超过一千万",
            ),
        ],
        run: topic_move,
    },
    CommandSpec {
        id: "topic.setFolded",
        title: "折叠或展开",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("folded", ParamKind::Bool, "是否折叠，不填则切换"),
        ],
        run: topic_set_folded,
    },
    CommandSpec {
        id: "topic.addParent",
        title: "插入上级主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新上级主题的标题，默认为空"),
        ],
        run: topic_edit::add_parent,
    },
    CommandSpec {
        id: "topic.addFloating",
        title: "在画布指定位置插入自由主题，返回新主题 id",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "x",
                ParamKind::Number,
                "相对中心主题的横坐标，向右为正，绝对值不超过一千万",
            ),
            req(
                "y",
                ParamKind::Number,
                "相对中心主题的纵坐标，向下为正，绝对值不超过一千万",
            ),
            opt("title", ParamKind::Text, "默认标题为自由主题"),
        ],
        run: topic_edit::add_floating,
    },
    CommandSpec {
        id: "topic.addCallout",
        title: "给每个选中的主题插入一个标注，按输入顺序返回标注 ID 数组 ids",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布上不重复的主题 ID 非空数组。任一目标已有标注则整批拒绝。可用 topic.setTitle 修改标注标题",
        )],
        run: topic_edit::add_callout,
    },
    CommandSpec {
        id: "edit.duplicate",
        title: "复制主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::duplicate,
    },
    CommandSpec {
        id: "edit.deleteSingleTopic",
        title: "删除单个主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::delete_single,
    },
    CommandSpec {
        id: "edit.clearText",
        title: "清空文本",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::clear_text,
    },
    CommandSpec {
        id: "topic.moveUp",
        title: "主题上移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_up,
    },
    CommandSpec {
        id: "topic.moveDown",
        title: "主题下移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_down,
    },
    CommandSpec {
        id: "topic.moveLeft",
        title: "主题左移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_left,
    },
    CommandSpec {
        id: "topic.moveRight",
        title: "主题右移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_right,
    },
    CommandSpec {
        id: "topic.moveToFirst",
        title: "移至最前",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_to_first,
    },
    CommandSpec {
        id: "topic.moveToLast",
        title: "移至最后",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_to_last,
    },
    CommandSpec {
        id: "topic.arrangeFront",
        title: "置于顶层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_front,
    },
    CommandSpec {
        id: "topic.arrangeBack",
        title: "置于底层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_back,
    },
    CommandSpec {
        id: "topic.arrangeForward",
        title: "上移一层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_forward,
    },
    CommandSpec {
        id: "topic.arrangeBackward",
        title: "下移一层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_backward,
    },
    CommandSpec {
        id: "topic.newSheetFromTopic",
        title: "从主题新建画布：把该主题及其子树复制成一张新画布，插在原画布之后",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新画布名称，默认用主题的标题"),
        ],
        run: topic_edit::new_sheet_from_topic,
    },
    CommandSpec {
        id: "outline.indent",
        title: "缩进",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::indent,
    },
    CommandSpec {
        id: "outline.outdent",
        title: "减少缩进",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::outdent,
    },
    CommandSpec {
        id: "view.toggleFoldAll",
        title: "折叠或展开所有次级分支",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "从哪个主题开始，默认画布的中心主题",
            ),
            SHEET,
            opt("folded", ParamKind::Bool, "折叠还是展开，不填则按现状切换"),
        ],
        run: topic_edit::toggle_fold_all,
    },
    CommandSpec {
        id: "view.foldToLevel",
        title: "折叠到第 N 级",
        effect: Effect::Edit,
        params: &[
            req(
                "level",
                ParamKind::Index,
                "显示到第几级（1–9），中心主题为第 0 级",
            ),
            SHEET,
        ],
        run: topic_edit::fold_to_level,
    },
    CommandSpec {
        id: "topic.width",
        title: "调整主题宽度",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("width", ParamKind::Index, "文本宽度；不填则回到适应文本"),
        ],
        run: topic_edit::width,
    },
    CommandSpec {
        id: "topic.alignLeft",
        title: "自由主题居左，按所选主题矩形最左边界对齐左沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Left),
    },
    CommandSpec {
        id: "topic.alignCenter",
        title: "自由主题垂直居中，以所选主题包围盒的竖直中线对齐各主题中心，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Center),
    },
    CommandSpec {
        id: "topic.alignRight",
        title: "自由主题居右，按所选主题矩形最右边界对齐右沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Right),
    },
    CommandSpec {
        id: "topic.alignTop",
        title: "自由主题居上，按所选主题矩形最上边界对齐上沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Top),
    },
    CommandSpec {
        id: "topic.alignMiddle",
        title: "自由主题水平居中，以所选主题包围盒的水平中线对齐各主题中心，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Middle),
    },
    CommandSpec {
        id: "topic.distributeV",
        title: "自由主题纵向等距分布，按中心从上向下均分边缘空隙，空间不足时从上沿起无缝排开，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少三个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::DistributeV),
    },
    CommandSpec {
        id: "topic.distributeH",
        title: "自由主题横向等距分布，按中心从左向右均分边缘空隙，空间不足时从左沿起无缝排开，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少三个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::DistributeH),
    },
    CommandSpec {
        id: "topic.alignBottom",
        title: "自由主题居下，按所选主题矩形最下边界对齐下沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Bottom),
    },
    CommandSpec {
        id: "topic.resetPosition",
        title: "重设位置",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::reset_position,
    },
    CommandSpec {
        id: "structure.set",
        title: "设置主题结构",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "structure",
                ParamKind::Text,
                "结构 ID，如 org.xmind.ui.logic.right，可省略 org.xmind.ui. 前缀",
            ),
        ],
        run: structure::set,
    },
    CommandSpec {
        id: "structure.followParent",
        title: "继承上级节点结构",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: structure::follow_parent,
    },
    CommandSpec {
        id: "marker.highlight",
        title: "在画布上突出带指定标记的主题，其他主题变淡。按大纲顺序返回匹配的主题 ID，含折叠分支",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt(
                "marker",
                ParamKind::Text,
                "标记 ID，如 priority-1，精确匹配。省略则关闭高亮",
            ),
        ],
        run: elements::highlight_marker,
    },
    CommandSpec {
        id: "marker.copyCut",
        title: "拷贝、剪切、删除或粘贴一个内置标记，窗口内跨标签页共享，粘贴替换同组标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "action",
                ParamKind::Text,
                "copy 拷贝，cut 剪切，delete 删除，paste 粘贴",
            ),
            opt(
                "marker",
                ParamKind::Text,
                "除 paste 外必填，指定该主题已有的标记 ID，如 priority-1",
            ),
        ],
        run: elements::marker_clipboard,
    },
    CommandSpec {
        id: "insert.marker",
        title: "插入标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "marker",
                ParamKind::Text,
                "标记 ID，如 priority-1、flag-red",
            ),
        ],
        run: elements::insert_marker,
    },
    CommandSpec {
        id: "marker.priorityByNumber",
        title: "按数字标记优先级",
        effect: Effect::Edit,
        params: &[TOPIC, req("number", ParamKind::Index, "优先级 1–7")],
        run: elements::priority_by_number,
    },
    CommandSpec {
        id: "marker.change",
        title: "换成同组其他标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("from", ParamKind::Text, "主题上现有的标记 ID"),
            req("to", ParamKind::Text, "同组里要换成的标记 ID"),
        ],
        run: elements::change_marker,
    },
    CommandSpec {
        id: "edit.keepTextOnly",
        title: "只保留文本，清除选中主题的标记、标签、链接、笔记和图片，保留标题、样式、子主题和资源。附件或不支持的数据会拒绝整批修改，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布内不重复的 ID 数组，整批一次撤销",
        )],
        run: edit_ext::keep_text_only,
    },
    CommandSpec {
        id: "edit.removeMarker",
        title: "移除标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("marker", ParamKind::Text, "只移除这个标记；不填则移除全部"),
        ],
        run: elements::remove_marker,
    },
    CommandSpec {
        id: "marker.removeFromAll",
        title: "从所有主题上移除该标记",
        effect: Effect::Edit,
        params: &[
            req(
                "marker",
                ParamKind::Text,
                "标记 ID，如 priority-1、flag-red",
            ),
            SHEET,
        ],
        run: elements::remove_marker_from_all,
    },
    CommandSpec {
        id: "insert.label",
        title: "插入标签",
        effect: Effect::Edit,
        params: &[TOPIC, req("label", ParamKind::Text, "标签文字")],
        run: elements::insert_label,
    },
    CommandSpec {
        id: "label.highlight",
        title: "在画布上突出带指定标签的主题，其他主题变淡。按大纲顺序返回匹配的主题 ID，含折叠分支",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt(
                "label",
                ParamKind::Text,
                "标签原文，区分大小写。省略则关闭高亮",
            ),
        ],
        run: elements::highlight_label,
    },
    CommandSpec {
        id: "label.delete",
        title: "删除标签",
        effect: Effect::Edit,
        params: &[TOPIC, req("label", ParamKind::Text, "要删除的标签文字")],
        run: elements::delete_label,
    },
    CommandSpec {
        id: "edit.removeLabel",
        title: "移除标签",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_labels,
    },
    CommandSpec {
        id: "insert.note",
        title: "插入笔记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "text",
                ParamKind::Text,
                "笔记内容（纯文本，可含换行）；与 html 二选一",
            ),
            opt(
                "html",
                ParamKind::Text,
                "富文本笔记 HTML；白名单净化后写入 realHTML 并同步抽取纯文本",
            ),
            DISCARD_FORMAT,
        ],
        run: notes_ext::insert_note,
    },
    CommandSpec {
        id: "note.edit",
        title: "编辑笔记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("text", ParamKind::Text, "新的笔记内容（纯文本）"),
            opt(
                "html",
                ParamKind::Text,
                "新的富文本笔记 HTML；白名单净化后写入 realHTML 并同步抽取纯文本",
            ),
            opt("remove", ParamKind::Bool, "删除笔记"),
            opt(
                "display",
                ParamKind::Text,
                "在画布上显示：icon 只显示图标、block 显示内容、sheet 跟随画布设置",
            ),
            DISCARD_FORMAT,
        ],
        run: notes_ext::edit_note,
    },
    CommandSpec {
        id: "edit.removeNote",
        title: "移除笔记",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_note,
    },
    CommandSpec {
        id: "insert.webLink",
        title: "插入网页链接",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("url", ParamKind::Text, "完整网址，如 https://example.com"),
        ],
        run: elements::insert_web_link,
    },
    CommandSpec {
        id: "attachment.remove",
        title: "解除指定主题与包内附件的关联，可撤销。保留资源条目和其他主题的引用，拒绝普通链接",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_attachment,
    },
    CommandSpec {
        id: "edit.removeLink",
        title: "移除链接",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_link,
    },
    CommandSpec {
        id: "edit.removeStickerImage",
        title: "移除主题上的贴纸、图片或方程（连同公式扩展），保留包内共享资源与其他字段",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_sticker_image,
    },
    CommandSpec {
        id: "insert.todo",
        title: "插入待办事项（写入 org.xmind.ui.task 扩展的 status=todo，保留其他字段）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::insert_todo,
    },
    CommandSpec {
        id: "todo.check",
        title: "将待办标记为已完成（status=done）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_check,
    },
    CommandSpec {
        id: "todo.uncheck",
        title: "将待办标记为未完成（status=todo）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_uncheck,
    },
    CommandSpec {
        id: "todo.cancel",
        title: "将待办标记为已取消（unconfirmed：暂写 status=cancelled）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_cancel,
    },
    CommandSpec {
        id: "todo.remove",
        title: "移除主题上的待办事项（移除 org.xmind.ui.task 扩展）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_remove,
    },
    CommandSpec {
        id: "insert.task",
        title: "插入任务（任务面板：主题关联、开始/截止、优先级、进度、负责人、创建者；start/due/duration 互补算，缺省时长 1 天）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("progress", ParamKind::Number, "初始进度百分比 0–100"),
            opt("priority", ParamKind::Index, "初始优先级 0–9"),
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒），缺省 1 天"),
            opt("creator", ParamKind::Text, "创建者名称"),
            opt(
                "assignees",
                ParamKind::Json,
                "负责人数组：字符串或对象 {name, role?, status?}",
            ),
            opt(
                "panel",
                ParamKind::Bool,
                "true 时返回值附带子任务汇总进度 rollupProgress",
            ),
        ],
        run: task::insert_task,
    },
    CommandSpec {
        id: "task.remove",
        title: "移除主题上的任务（移除 org.xmind.ui.task 扩展）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::task_remove,
    },
    CommandSpec {
        id: "task.progress",
        title: "设置任务进度（入参 0–100%，写入 0.0–1.0）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("progress", ParamKind::Number, "进度百分比 0–100"),
        ],
        run: task::task_progress,
    },
    CommandSpec {
        id: "task.priority",
        title: "设置任务优先级（整数 0–9）",
        effect: Effect::Edit,
        params: &[TOPIC, req("priority", ParamKind::Index, "优先级 0–9")],
        run: task::task_priority,
    },
    CommandSpec {
        id: "task.dates",
        title: "设置或清除任务的开始日期、截止日期、时长与锁定状态",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("lockDuration", ParamKind::Bool, "是否锁定时长"),
            opt("clearStart", ParamKind::Bool, "true 清除开始时间"),
            opt("clearDue", ParamKind::Bool, "true 清除截止时间"),
            opt("clearDuration", ParamKind::Bool, "true 清除时长"),
        ],
        run: task::task_dates,
    },
    CommandSpec {
        id: "task.duration",
        title: "设置任务时长与固定/自动计算模式（fixed/auto）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("mode", ParamKind::Text, "fixed（固定）或 auto（自动计算）"),
        ],
        run: task::task_duration,
    },
    CommandSpec {
        id: "task.assignee",
        title: "设置、添加或移除任务负责人列表",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "assignees",
                ParamKind::Json,
                "完整负责人数组（替换）：字符串或对象 {name, role?, status?}",
            ),
            opt(
                "add",
                ParamKind::Text,
                "追加单个负责人（可搭配 role/status 创建对象条目）",
            ),
            opt("remove", ParamKind::Text, "移除单个负责人"),
            opt(
                "role",
                ParamKind::Text,
                "负责人职责，如 owner/assignee（搭配 add）",
            ),
            opt(
                "status",
                ParamKind::Text,
                "协作邀请状态 invited/accepted/declined/completed（搭配 add）",
            ),
            opt("setStatus", ParamKind::Text, "邀请状态流转（需搭配 name）"),
            opt("name", ParamKind::Text, "setStatus 的目标负责人"),
        ],
        run: task::task_assignee,
    },
    CommandSpec {
        id: "task.dependency",
        title: "添加或移除任务依赖关系（FS/SS/FF/SF）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("target", ParamKind::Topic, "前置任务主题 ID"),
            opt("type", ParamKind::Text, "依赖类型：FS（默认）/SS/FF/SF"),
            opt("remove", ParamKind::Bool, "true 移除该依赖"),
        ],
        run: task::task_dependency,
    },
    CommandSpec {
        id: "task.highlight",
        title: "按完成状态突出画布上的任务或待办：匹配集合写入 org.xmind.ui.task.highlight 扩展，布局与导出输出高亮标记（取消是独立第三态，done/todo 不命中）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "filter",
                ParamKind::Text,
                "done（已完成，默认）、todo（未完成）或 all",
            ),
            opt("clear", ParamKind::Bool, "true 时清除画布上的任务高亮标记"),
        ],
        run: task_ext::task_highlight,
    },
    CommandSpec {
        id: "zone.create",
        title: "在指定画布创建专区（写入 sheet.extra[\"zones\"]）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("title", ParamKind::Text, "专区标题"),
            opt("x", ParamKind::Number, "横坐标，默认 0"),
            opt("y", ParamKind::Number, "纵坐标，默认 0"),
            opt("width", ParamKind::Number, "宽度，默认 320"),
            opt("height", ParamKind::Number, "高度，默认 200"),
            opt("items", ParamKind::Json, "专区包含的主题 ID 字符串数组"),
            opt("folded", ParamKind::Bool, "是否折叠，默认 false"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比，默认 false"),
            opt(
                "autoFitContent",
                ParamKind::Bool,
                "是否自动适配内容，默认 false",
            ),
        ],
        run: zone::create,
    },
    CommandSpec {
        id: "zone.fromSelection",
        title: "从选中的同画布主题创建专区",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::TopicSelection,
                "单个主题 ID 或同画布主题 ID 数组",
            ),
            SHEET,
            opt("title", ParamKind::Text, "专区标题"),
            opt("x", ParamKind::Number, "横坐标，默认 0"),
            opt("y", ParamKind::Number, "纵坐标，默认 0"),
            opt("width", ParamKind::Number, "宽度，默认 320"),
            opt("height", ParamKind::Number, "高度，默认 200"),
            opt("folded", ParamKind::Bool, "是否折叠，默认 false"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比，默认 false"),
            opt(
                "autoFitContent",
                ParamKind::Bool,
                "是否自动适配内容，默认 true",
            ),
        ],
        run: zone::from_selection,
    },
    CommandSpec {
        id: "zone.editTitle",
        title: "编辑专区纯文本标题，拒绝覆盖富文本 attributedTitle",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            req("title", ParamKind::Text, "新标题"),
        ],
        run: zone::edit_title,
    },
    CommandSpec {
        id: "zone.resize",
        title: "调整专区大小、位置或锁定纵横比",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("width", ParamKind::Number, "新宽度（> 0）"),
            opt("height", ParamKind::Number, "新高度（> 0）"),
            opt("x", ParamKind::Number, "新横坐标"),
            opt("y", ParamKind::Number, "新纵坐标"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比"),
        ],
        run: zone::resize,
    },
    CommandSpec {
        id: "zone.autoFit",
        title: "开启或关闭专区自动调整大小，可选同步写入适配后的尺寸与位置",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("enabled", ParamKind::Bool, "是否开启自动适配，默认 true"),
            opt(
                "width",
                ParamKind::Number,
                "适配后宽度，须与 height 成对提供",
            ),
            opt(
                "height",
                ParamKind::Number,
                "适配后高度，须与 width 成对提供",
            ),
            opt("x", ParamKind::Number, "适配后横坐标，须与 y 成对提供"),
            opt("y", ParamKind::Number, "适配后纵坐标，须与 x 成对提供"),
        ],
        run: zone::auto_fit,
    },
    CommandSpec {
        id: "zone.fold",
        title: "折叠专区",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::fold,
    },
    CommandSpec {
        id: "zone.unfold",
        title: "展开专区",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::unfold,
    },
    CommandSpec {
        id: "zone.duplicate",
        title: "复制专区并偏移位置，保留样式与未知字段",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("dx", ParamKind::Number, "水平偏移，默认 24"),
            opt("dy", ParamKind::Number, "垂直偏移，默认 24"),
            opt(
                "copyItems",
                ParamKind::Bool,
                "是否复制 items 归属列表，默认 false",
            ),
        ],
        run: zone::duplicate,
    },
    CommandSpec {
        id: "zone.deleteOnly",
        title: "仅移除专区容器，保留其中的主题",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::delete_only,
    },
    CommandSpec {
        id: "zone.clearContent",
        title: "清空专区 items 归属列表，不删除主题本身",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::clear_content,
    },
    CommandSpec {
        id: "zone.createByDrag",
        title: "按拖拽矩形 (x1, y1)-(x2, y2) 创建专区",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("x1", ParamKind::Number, "起点横坐标"),
            req("y1", ParamKind::Number, "起点纵坐标"),
            req("x2", ParamKind::Number, "终点横坐标"),
            req("y2", ParamKind::Number, "终点纵坐标"),
            opt("title", ParamKind::Text, "专区标题"),
            opt("items", ParamKind::Json, "专区包含的主题 ID 数组"),
        ],
        run: zone::create_by_drag,
    },
    CommandSpec {
        id: "zone.resizeToFit",
        title: "按专区内包含主题的布局包围盒自动调整专区尺寸",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("padding", ParamKind::Number, "四边留白像素，默认 24"),
        ],
        run: zone::resize_to_fit,
    },
    CommandSpec {
        id: "zone.arrangeFront",
        title: "专区置于顶层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_front,
    },
    CommandSpec {
        id: "zone.arrangeBack",
        title: "专区置于底层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_back,
    },
    CommandSpec {
        id: "zone.arrangeForward",
        title: "专区上移一层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_forward,
    },
    CommandSpec {
        id: "zone.arrangeBackward",
        title: "专区下移一层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_backward,
    },
    CommandSpec {
        id: "insert.topicLink",
        title: "插入主题链接（xmind:#<topicId>），可选同时为目标添加返回链接并一步撤销",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("target", ParamKind::Topic, "目标主题 ID"),
            opt(
                "backlink",
                ParamKind::Bool,
                "true 时同时在目标主题添加返回链接",
            ),
        ],
        run: link_image::insert_topic_link,
    },
    CommandSpec {
        id: "insert.fileLink",
        title: "插入本地文件链接（规范化为 file:/// URI），拒绝覆盖包内附件",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "本地文件绝对路径或 file: URI"),
        ],
        run: link_image::insert_file_link,
    },
    CommandSpec {
        id: "insert.folderLink",
        title: "插入本地文件夹链接（规范化为带尾部 / 的 file:/// URI），拒绝覆盖包内附件",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "本地文件夹绝对路径或 file: URI"),
        ],
        run: link_image::insert_folder_link,
    },
    CommandSpec {
        id: "link.webDisplayMode",
        title: "设置网页链接显示方式：icon（图标）、preview（链接预览）或 embed（嵌入内容）；preview/embed 传 fetch:true 时真实抓取并缓存预览元数据",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("mode", ParamKind::Text, "icon、preview 或 embed"),
            opt(
                "embedWidth",
                ParamKind::Number,
                "嵌入宽度 100–1920，默认 480",
            ),
            opt(
                "embedHeight",
                ParamKind::Number,
                "嵌入高度 100–1920，默认 271",
            ),
            opt(
                "fetch",
                ParamKind::Bool,
                "preview/embed 是否真实抓取链接元数据写入缓存，默认 false",
            ),
        ],
        run: link_image::link_web_display_mode,
    },
    CommandSpec {
        id: "link.resetEmbedSize",
        title: "重设网页嵌入尺寸为默认 480×271",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: link_image::link_reset_embed_size,
    },
    CommandSpec {
        id: "image.size",
        title: "设置主题图片宽、高或锁定纵横比，拒绝修改公式渲染图",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("width", ParamKind::Number, "图片宽度（> 0）"),
            opt("height", ParamKind::Number, "图片高度（> 0）"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比"),
        ],
        run: link_image::image_size,
    },
    CommandSpec {
        id: "image.resetSize",
        title: "重设图片尺寸（移除 width 与 height，保留其他字段）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: link_image::image_reset_size,
    },
    CommandSpec {
        id: "image.border",
        title: "设置图片边框颜色（#RRGGBB/#RRGGBBAA）与粗细（>= 0）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "borderColor",
                ParamKind::Text,
                "边框颜色 #RRGGBB 或 #RRGGBBAA",
            ),
            opt("borderWidth", ParamKind::Number, "边框粗细（>= 0）"),
        ],
        run: link_image::image_border,
    },
    CommandSpec {
        id: "image.shadow",
        title: "开启或关闭图片阴影",
        effect: Effect::Edit,
        params: &[TOPIC, req("shadowVisible", ParamKind::Bool, "是否显示阴影")],
        run: link_image::image_shadow,
    },
    CommandSpec {
        id: "image.opacity",
        title: "设置图片不透明度（0.0–1.0）",
        effect: Effect::Edit,
        params: &[TOPIC, req("opacity", ParamKind::Number, "不透明度 0.0–1.0")],
        run: link_image::image_opacity,
    },
    CommandSpec {
        id: "numbering.setPattern",
        title: "设置编号格式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "pattern",
                ParamKind::Text,
                "numeral-arabic（1.2.3.）、alphabet-uppercase（A.B.C.）、alphabet-lowercase（a.b.c.）、numeral-roman（I.II.III.）",
            ),
        ],
        run: elements::set_pattern,
    },
    CommandSpec {
        id: "numbering.none",
        title: "移除编号",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_numbering,
    },
    CommandSpec {
        id: "numbering.tiered",
        title: "分级编号",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: elements::tiered,
    },
    CommandSpec {
        id: "numbering.restart",
        title: "重新开始编号",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: elements::restart,
    },
    CommandSpec {
        id: "numbering.applyToSiblings",
        title: "编号应用到并列主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::apply_to_siblings,
    },
    CommandSpec {
        id: "text.fontFamily",
        title: "字体",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "字体名，可为逗号分隔的列表；不填则清除主题自己的设置",
            ),
        ],
        run: style::font_family,
    },
    CommandSpec {
        id: "text.fontSize",
        title: "字号",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "字号，如 14 或 14pt；不填则清除主题自己的设置",
            ),
        ],
        run: style::font_size,
    },
    CommandSpec {
        id: "text.fontSizeUp",
        title: "加大字体，每个主题在当前字号上增加 1pt，返回 count 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布内不重复的 ID 数组，字号须保持正数，整批一次撤销",
        )],
        run: style::font_size_up,
    },
    CommandSpec {
        id: "text.fontSizeDown",
        title: "减小字体，每个主题在当前字号上减少 1pt，返回 count 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布内不重复的 ID 数组，字号须保持正数，整批一次撤销",
        )],
        run: style::font_size_down,
    },
    CommandSpec {
        id: "text.fontWeight",
        title: "字重",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "normal、bold 或 1–1000 的数字；不填则清除主题自己的设置",
            ),
            opt("italic", ParamKind::Bool, "同时设为斜体或取消斜体"),
        ],
        run: style::font_weight,
    },
    CommandSpec {
        id: "text.bold",
        title: "粗体",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::bold,
    },
    CommandSpec {
        id: "text.italic",
        title: "斜体",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::italic,
    },
    CommandSpec {
        id: "text.underline",
        title: "下划线",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::underline,
    },
    CommandSpec {
        id: "text.strikethrough",
        title: "删除线",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::strikethrough,
    },
    CommandSpec {
        id: "text.transform",
        title: "大小写",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "manual（不变）、uppercase、lowercase、capitalize；不填则清除主题自己的设置",
            ),
        ],
        run: style::text_transform_cmd,
    },
    CommandSpec {
        id: "text.align",
        title: "文字对齐",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "left、center、right；不填则清除主题自己的设置",
            ),
        ],
        run: style::text_align_cmd,
    },
    CommandSpec {
        id: "text.color",
        title: "文字颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB 或 #RRGGBBAA；不填则清除主题自己的设置，回到风格的文字颜色。「跟随分支」还不支持",
            ),
        ],
        run: style::text_color,
    },
    CommandSpec {
        id: "style.shape",
        title: "主题形状",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "形状 ID，如 roundedRect，可带 org.xmind.topicShape. 前缀；不填则清除主题自己的设置",
            ),
        ],
        run: style::shape,
    },
    CommandSpec {
        id: "style.callout.shape",
        title: "标注形状",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "roundedRect、rect、ellipse；不填则清除主题自己的设置",
            ),
        ],
        run: style::callout_shape_cmd,
    },
    CommandSpec {
        id: "style.fillColor",
        title: "填充颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA 或 none（无填充）；不填则清除主题自己的设置",
            ),
            opt("opacity", ParamKind::Text, "不透明度 0–1"),
        ],
        run: style::fill_color,
    },
    CommandSpec {
        id: "style.fillPattern",
        title: "填充方式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、solid、solid-hand-drawn、hachure、hachure-left-hand、hachure-thin、crossing、crossing-thin；不填则清除主题自己的设置",
            ),
        ],
        run: style::fill_pattern_cmd,
    },
    CommandSpec {
        id: "style.borderColor",
        title: "边框颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA 或 none；不填则清除主题自己的设置",
            ),
        ],
        run: style::border_color,
    },
    CommandSpec {
        id: "style.borderWidth",
        title: "边框粗细",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "长度，如 2 或 2pt，0 为无边框；不填则清除主题自己的设置",
            ),
        ],
        run: style::border_width,
    },
    CommandSpec {
        id: "style.borderPattern",
        title: "边框样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、solid、dash、dot、dash-dot、dash-dot-dot、round-dot、handdrawn-solid、handdrawn-dash；不填则清除主题自己的设置",
            ),
        ],
        run: style::border_pattern,
    },
    CommandSpec {
        id: "style.branchShape",
        title: "分支线形状",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "roundedElbow、elbow、straight、curve、bight、fold、roundedfold、brace，可带 org.xmind.branchConnection. 前缀；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_shape_cmd,
    },
    CommandSpec {
        id: "style.branchColor",
        title: "分支线颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA 或 none；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_color,
    },
    CommandSpec {
        id: "style.branchPattern",
        title: "分支线样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、solid、dash、dot、dash-dot、dash-dot-dot、round-dot、handdrawn-solid、handdrawn-dash；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_pattern,
    },
    CommandSpec {
        id: "style.branchEndArrow",
        title: "分支线终点样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "箭头 ID，如 spearhead、triangle、none，可带 org.xmind.arrowShape. 前缀；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_end_arrow,
    },
    CommandSpec {
        id: "style.preset",
        title: "快速样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "value",
                ParamKind::Text,
                "default（默认）、important（极其重要）、minor（重要）、expired（删去）",
            ),
        ],
        run: style::preset,
    },
    CommandSpec {
        id: "edit.cut",
        title: "剪切普通主题子树到窗口内，返回原根 ID 数组 roots、主题总数 count 和建议选中的 next。一步撤销保留剪贴板，不影响系统剪贴板",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "普通主题 ID 或同画布不重复的 ID 数组，按文档顺序剪切，祖孙重选只剪一次",
        )],
        run: clipboard::cut,
    },
    CommandSpec {
        id: "edit.copy",
        title: "拷贝主题子树到窗口内，返回文档顺序的根 ID 数组 roots 和主题总数 count。祖孙重选只拷贝一次，不影响系统剪贴板",
        effect: Effect::View,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同画布不重复的 ID 数组，标注等附属项随宿主拷贝",
        )],
        run: clipboard::copy,
    },
    CommandSpec {
        id: "edit.paste",
        title: "将窗口内拷贝的子树追加为目标的子主题，返回新根 ID 数组 ids。跨文档粘贴时包内资源字节真实迁移进目标包并改写引用；指向选区外的主题引用跨文档明确拒绝、同文档要求目标仍存在",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::Topic,
            "接收子树的单个主题 ID，先在本窗口执行 edit.copy 或 edit.cut",
        )],
        run: clipboard::paste,
    },
    CommandSpec {
        id: "edit.copyStyle",
        title: "拷贝单个主题自身的文本、形状、填充、边框和分支线属性到窗口内，返回 properties，不含继承样式和快速样式类别",
        effect: Effect::View,
        params: &[TOPIC],
        run: style::copy_style,
    },
    CommandSpec {
        id: "edit.pasteStyle",
        title: "用窗口内拷贝的样式替换已支持的自身属性，保留未知属性和快速样式类别，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "目标主题 ID 或同一画布内不重复的 ID 数组，整批一次撤销。须先在同一窗口执行 edit.copyStyle",
        )],
        run: style::paste_style,
    },
    CommandSpec {
        id: "style.updateSameLevel",
        title: "用单个源主题自身支持的样式替换同页同深的其他普通主题的对应属性，保留未知属性和快速样式，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::update_same_level,
    },
    CommandSpec {
        id: "style.updateSameType",
        title: "用单个源主题自身支持的样式替换本页主类别相同的其他主题（中心、主分支、细分、自由、概要或标注）的对应属性，保留未知属性和快速样式，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::update_same_type,
    },
    CommandSpec {
        id: "style.updateSubtopics",
        title: "用单个源主题自身支持的样式替换该主题下各层普通子主题（不含附属分支）的对应属性，保留未知属性和快速样式，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::update_subtopics,
    },
    CommandSpec {
        id: "edit.resetStyle",
        title: "重设样式",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::reset_style,
    },
    CommandSpec {
        id: "sheet.add",
        title: "新建画布",
        effect: Effect::Edit,
        params: &[opt("title", ParamKind::Text, "画布名称")],
        run: sheet_add,
    },
    CommandSpec {
        id: "sheet.copy",
        title: "拷贝整张画布到窗口内独立快照，返回 id、title 和主题数 count。关系线、专区、层序、外框与概要随快照复制并在粘贴时重映射；包内缺失资源拒绝拷贝",
        effect: Effect::View,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "源画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: clipboard::copy_sheet,
    },
    CommandSpec {
        id: "sheet.paste",
        title: "将窗口内的画布快照插到指定画布之后，保留原名，返回 id、sheetIndex 和 rootTopic。跨文档粘贴时资源字节真实迁移、关系线/专区/层序/外框引用全部重映射到新 ID；画布外主题引用跨文档明确拒绝",
        effect: Effect::Edit,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "插入位置左侧的画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: clipboard::paste_sheet,
    },
    CommandSpec {
        id: "sheet.duplicate",
        title: "复制画布并插在原画布之后，返回新画布 id、sheetIndex 和 rootTopic。关系线、专区、层序、外框与概要一步重映射到新 ID，被引用主题在副本内重新获得删除保护；画布外引用仍拒绝",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "源画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt("title", ParamKind::Text, "副本名称，默认在原名后加「副本」"),
        ],
        run: sheet_fields::duplicate,
    },
    CommandSpec {
        id: "sheet.prev",
        title: "切换到上一张画布，返回 sheet、sheetIndex 和 moved。到达开头不循环",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "起始画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: sheet_prev,
    },
    CommandSpec {
        id: "sheet.next",
        title: "切换到下一张画布，返回 sheet、sheetIndex 和 moved。到达末尾不循环",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "起始画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: sheet_next,
    },
    CommandSpec {
        id: "sheet.rename",
        title: "重命名画布",
        effect: Effect::Edit,
        params: &[
            req("sheet", ParamKind::Sheet, "画布 ID 或序号"),
            req("title", ParamKind::Text, "新名称"),
        ],
        run: sheet_rename,
    },
    CommandSpec {
        id: "sheet.remove",
        title: "删除画布",
        effect: Effect::Edit,
        params: &[req("sheet", ParamKind::Sheet, "画布 ID 或序号")],
        run: sheet_remove,
    },
    CommandSpec {
        id: "sheet.move",
        title: "调整画布顺序",
        effect: Effect::Edit,
        params: &[
            req("sheet", ParamKind::Sheet, "画布 ID 或序号"),
            req("index", ParamKind::Index, "移到第几个位置（从 0 开始）"),
        ],
        run: sheet_fields::move_sheet,
    },
    CommandSpec {
        id: "pref.floatingToolbar",
        title: "设置浮动工具栏显示模式，桌面重启保留，独立会话仅本次有效",
        effect: Effect::View,
        params: &[req(
            "mode",
            ParamKind::Text,
            "always 始终显示，reclick 再次单击已选主题后显示，never 从不显示",
        )],
        run: |s, args| {
            let mode =
                text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
            if !Session::FLOATING_MODES.contains(&mode) {
                return Err(CommandError::BadArgs(format!(
                    "未知的浮动工具栏模式 {mode}"
                )));
            }
            s.set_preference("floatingToolbar", json!(mode))?;
            Ok(json!({"mode": mode}))
        },
    },
    CommandSpec {
        id: "pref.appearance",
        title: "设置外观模式（桌面持久化，不影响文档内容）",
        effect: Effect::View,
        params: &[req(
            "mode",
            ParamKind::Text,
            "外观模式：auto=跟随系统, default=浅色, dark=深色",
        )],
        run: |s, args| -> Result<Value, CommandError> {
            let mode = text(args, "mode")
                .filter(|v| Session::APPEARANCES.contains(v))
                .ok_or_else(|| {
                    CommandError::BadArgs("外观模式应为 auto、default 或 dark".into())
                })?;
            s.set_preference("appearance", json!(mode))?;
            Ok(json!({"mode": mode}))
        },
    },
    CommandSpec {
        id: "pref.defaultZoom",
        title: "设置新建和打开文档的默认缩放，已有标签页保持原比例。桌面重启保留，独立会话仅本次有效",
        effect: Effect::View,
        params: &[req(
            "percent",
            ParamKind::Index,
            "全部档位：50 80 100 120 150 200 300",
        )],
        run: |s, args| {
            let percent = index(args, "percent")
                .filter(|v| Session::DEFAULT_ZOOMS.contains(v))
                .ok_or_else(|| {
                    CommandError::BadArgs("percent 须为档位之一：50 80 100 120 150 200 300".into())
                })?;
            s.set_preference("defaultZoom", json!(percent))?;
            Ok(json!({"percent": percent}))
        },
    },
    CommandSpec {
        id: "pref.addTopicButton",
        title: "控制选中主题旁的加号，省略 enabled 则切换。桌面跨页保存，独立会话仅本次有效",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or_else(|| !s.add_topic_button());
            s.set_preference("addTopicButton", json!(enabled))?;
            Ok(json!({"enabled": enabled}))
        },
    },
    CommandSpec {
        id: "pref.guideline",
        title: "始终显示智能辅助线，省略 enabled 则切换。开启时覆盖各标签页开关，关闭后恢复各页设置。桌面持久保存，独立会话仅本次有效",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or_else(|| !s.always_guideline());
            s.set_preference("guideline", json!(enabled))?;
            Ok(json!({"enabled": enabled, "visible": s.show_guideline()}))
        },
    },
    CommandSpec {
        id: "topic.smartGuideline",
        title: "当前标签页拖动主题时显示对齐提示，省略 enabled 则切换，不自动吸附",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args: &Args| -> Result<Value, CommandError> {
            let enabled = flag(args, "enabled").unwrap_or(!s.view.smart_guideline);
            s.view.smart_guideline = enabled;
            Ok(json!({"enabled": enabled, "visible":s.show_guideline()}))
        },
    },
    CommandSpec {
        id: "map.overview",
        title: "显示或隐藏当前标签页的画布概览，省略 enabled 则切换。导图中可点击定位、拖动视口",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or(!s.view.overview);
            s.view.overview = enabled;
            Ok(json!({"enabled":enabled}))
        },
    },
    CommandSpec {
        id: "map.topicCount",
        title: "统计画布全部主题的标题，含折叠和附属主题。汉字逐字计，其他连续字母或数字计一词，字符数含空白",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt(
                "enabled",
                ParamKind::Bool,
                "连接窗口时是否显示统计，默认显示。无窗口时只返回统计结果",
            ),
        ],
        run: sheet_fields::topic_count,
    },
    CommandSpec {
        id: "map.coloredBranch",
        title: "开关彩虹分支或切换线色组，保留背景和主题样式。画布已有手动分支色覆盖时拒绝",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "value",
                ParamKind::Text,
                "none 关闭，bay 海湾、mist 松雾或 clay 陶土开启并按组轮换",
            ),
        ],
        run: palette::colored_branch,
    },
    CommandSpec {
        id: "map.background",
        title: "设置画布背景色，或应用一整套背景、主题和分支配色",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB 或 #RRGGBBAA；省略 value 和 palette 则回到风格的背景",
            ),
            opt(
                "palette",
                ParamKind::Text,
                "应用原创方案 bay 海湾、mist 松雾或 clay 陶土。保留手动背景及主题样式，与 value 互斥",
            ),
        ],
        run: sheet_fields::background,
    },
    CommandSpec {
        id: "text.cjkFont",
        title: "中日韩字体",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("value", ParamKind::Text, "字体名；不填则清除画布的设置"),
        ],
        run: sheet_fields::cjk_font,
    },
    CommandSpec {
        id: "structure.unbalancedRightCount",
        title: "固定思维导图右侧主分支数并关闭自动平衡，保持分支顺序",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "count",
                ParamKind::Index,
                "右侧主分支数，从 0 到主分支总数，不能拆开外框或概要",
            ),
        ],
        run: structure::set_right_count,
    },
    CommandSpec {
        id: "map.balance",
        title: "思维导图自动左右平衡（关闭时恢复原手动分侧，首次关闭固定当前分侧）",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: structure::balance,
    },
    CommandSpec {
        id: "map.taperedLine",
        title: "主分支线条渐细",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::tapered_line,
    },
    CommandSpec {
        id: "map.flexibleFloating",
        title: "灵活自由主题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::flexible_floating,
    },
    CommandSpec {
        id: "map.topicOverlap",
        title: "主题层叠",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::topic_overlap,
    },
    CommandSpec {
        id: "map.autoColorFloating",
        title: "自动着色自由主题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::auto_color_floating,
    },
    CommandSpec {
        id: "map.relLineFollowTopic",
        title: "联系线颜色跟随主题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::rel_line_follow_topic,
    },
    CommandSpec {
        id: "map.compact",
        title: "切换画布紧凑布局（写入 compactLayoutModeLevel=Second，关闭时清除）",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: element_style::map_compact,
    },
    CommandSpec {
        id: "map.texture",
        title: "设置或清除画布背景纹理（org.xmind.ui.background-texture：grid/dots/none）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "style",
                ParamKind::Text,
                "纹理样式：grid、dots 或 none（清除）",
            ),
            opt("color", ParamKind::Text, "纹理颜色 #RRGGBB 或 #RRGGBBAA"),
            opt("opacity", ParamKind::Number, "不透明度 0.0–1.0"),
            opt(
                "density",
                ParamKind::Text,
                "纹理密度：sparse、normal 或 dense",
            ),
        ],
        run: element_style::map_texture,
    },
    CommandSpec {
        id: "task.displayInTopic",
        title: "切换画布上是否在主题中显示任务信息（写原版 topicTasksDisplay，布局输出任务信息行）",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: task_ext::task_display_in_topic,
    },
    CommandSpec {
        id: "task.globalSettings",
        title: "设置全局任务选项（跳过非工作日、隐藏创建者、项目日历名）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("skipNonWorkingDays", ParamKind::Bool, "是否跳过非工作日"),
            opt("hideCreator", ParamKind::Bool, "是否隐藏任务创建者"),
            opt("calendar", ParamKind::Text, "项目日历名称，空串清除"),
        ],
        run: task_ext::task_global_settings,
    },
    CommandSpec {
        id: "task.workingDays",
        title: "设置项目工作日日历（周工作日 0–6 与例外规则）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "workingDays",
                ParamKind::Json,
                "周工作日整数数组（0=周日..6=周六）",
            ),
            opt(
                "exceptions",
                ParamKind::Json,
                "例外规则对象数组 [{date, working, repeat?}]",
            ),
            opt("name", ParamKind::Text, "日历名称，空串清除"),
            opt("importIcs", ParamKind::Text, "从 .ics 文件导入非工作日事件"),
            opt(
                "exportIcs",
                ParamKind::Text,
                "把非工作日例外保存为 .ics 文件",
            ),
        ],
        run: task_ext::task_working_days,
    },
    CommandSpec {
        id: "map.watermark",
        title: "设置或清除画布水印（org.xmind.ui.watermark）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            ENABLED,
            opt("kind", ParamKind::Text, "text（默认）或 image"),
            opt("text", ParamKind::Text, "文字水印内容"),
            opt("src", ParamKind::Text, "图片水印资源地址"),
            opt("fontFamily", ParamKind::Text, "字体名"),
            opt("fontSize", ParamKind::Number, "字号 6–200"),
            opt("color", ParamKind::Text, "颜色 #RRGGBB 或 #RRGGBBAA"),
            opt("opacity", ParamKind::Number, "不透明度 0.0–1.0"),
            opt("rotation", ParamKind::Number, "旋转角度 -180–180"),
            opt("scale", ParamKind::Number, "缩放 0.1–5.0"),
            opt("density", ParamKind::Text, "密度：sparse、normal 或 dense"),
        ],
        run: map_format::map_watermark,
    },
    CommandSpec {
        id: "map.globalFont",
        title: "设置或清除画布全局字体（fo:font-family）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("value", ParamKind::Text, "字体名，空串或省略清除"),
        ],
        run: map_format::map_global_font,
    },
    CommandSpec {
        id: "map.branchLineWidth",
        title: "设置或清除画布全局分支线粗细及渐细开关",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "value",
                ParamKind::Text,
                "线宽如 2、2pt、thin/medium/thick，空串清除",
            ),
            opt("tapered", ParamKind::Bool, "是否开启渐细"),
        ],
        run: map_format::map_branch_line_width,
    },
    CommandSpec {
        id: "map.uniformLength",
        title: "切换画布统一同级主题长度",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_uniform_length,
    },
    CommandSpec {
        id: "map.freeBranch",
        title: "切换画布分支自由布局",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_free_branch,
    },
    CommandSpec {
        id: "map.handDrawn",
        title: "切换画布手绘风格",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_hand_drawn,
    },
    CommandSpec {
        id: "map.showBoundaryTitle",
        title: "切换是否显示外框标题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_show_boundary_title,
    },
    CommandSpec {
        id: "map.showRelTitle",
        title: "切换是否显示联系标题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: advanced_style::map_show_rel_title,
    },
    CommandSpec {
        id: "text.colorFollowBranch",
        title: "开关主题文字颜色跟随分支",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: advanced_style::text_color_follow_branch,
    },
    CommandSpec {
        id: "style.branchWidth",
        title: "设置或清除主题分支线粗细与渐细开关",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "线宽如 2、2pt、thin/medium/thick，空串清除",
            ),
            opt("tapered", ParamKind::Bool, "是否开启渐细"),
        ],
        run: advanced_style::style_branch_width,
    },
    CommandSpec {
        id: "style.branchColored",
        title: "设置或清除主题彩虹分支配色（none/bay/mist/clay）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、bay、mist 或 clay，省略或空串清除",
            ),
        ],
        run: advanced_style::style_branch_colored,
    },
    CommandSpec {
        id: "style.summary.shape",
        title: "设置或清除概要括号形状（org.xmind.summaryShape.*）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "概要主题 ID"),
            opt(
                "value",
                ParamKind::Text,
                "形状短名如 curly/bracket/angle，空串或省略清除",
            ),
        ],
        run: advanced_style::summary_shape,
    },
    CommandSpec {
        id: "style.summary.line",
        title: "设置或清除概要线条颜色、粗细与线型",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "概要主题 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: advanced_style::summary_line,
    },
    CommandSpec {
        id: "style.zone.fill",
        title: "设置或清除专区填充颜色、不透明度与填充方式",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("opacity", ParamKind::Text, "不透明度 0–1，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "填充方式如 solid/hachure，空串清除",
            ),
        ],
        run: advanced_style::zone_fill,
    },
    CommandSpec {
        id: "style.zone.border",
        title: "设置或清除专区边框颜色、粗细与线型",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: advanced_style::zone_border,
    },
    CommandSpec {
        id: "style.grid.columns",
        title: "设置或清除网格列数（1–999）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("columns", ParamKind::Index, "网格列数 1–999，省略则清除"),
        ],
        run: advanced_style::grid_columns,
    },
    CommandSpec {
        id: "style.grid.cellAlign",
        title: "设置或清除网格单元格内容对齐方式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "align",
                ParamKind::Text,
                "九宫格对齐如 top-left/center/bottom-right，空串或省略清除",
            ),
        ],
        run: advanced_style::grid_cell_align,
    },
    CommandSpec {
        id: "style.grid.cellFill",
        title: "设置或清除网格单元格填充颜色与填充方式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt(
                "pattern",
                ParamKind::Text,
                "填充方式如 solid/hachure，空串清除",
            ),
        ],
        run: rich_elements::grid_cell_fill,
    },
    CommandSpec {
        id: "style.grid.cellBorder",
        title: "设置或清除网格单元格边框颜色、粗细与线型",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 1.5pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: rich_elements::grid_cell_border,
    },
    CommandSpec {
        id: "style.matrix.borders",
        title: "设置或清除矩阵单元格边框合并方式（merged/unmerged）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "merged 或 unmerged，省略或空串清除",
            ),
        ],
        run: rich_elements::matrix_borders,
    },
    CommandSpec {
        id: "note.richText",
        title: "写入富文本笔记（同步生成 plain/ops/realHTML），空 ops 移除笔记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "ops",
                ParamKind::Json,
                "富文本操作数组 [{insert, attributes?}]，空数组清除",
            ),
        ],
        run: rich_elements::note_rich_text,
    },
    CommandSpec {
        id: "audio.remove",
        title: "移除主题上的语音备注扩展（保留包内共享资源）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: rich_elements::audio_remove,
    },
    CommandSpec {
        id: "insert.equation",
        title: "在主题上插入或更新数学方程（LaTeX）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("latex", ParamKind::Text, "LaTeX 方程内容"),
            opt("size", ParamKind::Text, "small/medium/large 或 pt 字号"),
        ],
        run: rich_elements::insert_equation,
    },
    CommandSpec {
        id: "equation.resize",
        title: "调整主题方程尺寸",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("width", ParamKind::Number, "新宽度（> 0）"),
            opt("height", ParamKind::Number, "新高度（> 0）"),
        ],
        run: rich_elements::equation_resize,
    },
    CommandSpec {
        id: "image.rotateLeft",
        title: "将主题图片逆时针旋转 90°（拒绝公式渲染图）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: rich_elements::image_rotate_left,
    },
    CommandSpec {
        id: "insert.embedLink",
        title: "插入网页嵌入链接：真实抓取目标页 oEmbed/og/iframe 元数据并打包缩略图，离线目标明确报错（fetch:false 显式离线插入），写入 href 与 linkPreview.mode=embed",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("url", ParamKind::Text, "完整 http:// 或 https:// 网址"),
            opt(
                "width",
                ParamKind::Number,
                "嵌入宽度 100–1920，默认 480；oEmbed 报告尺寸时优先采用",
            ),
            opt(
                "height",
                ParamKind::Number,
                "嵌入高度 100–1920，默认 271；oEmbed 报告尺寸时优先采用",
            ),
            opt(
                "fetch",
                ParamKind::Bool,
                "是否真实抓取嵌入元数据，默认 true；目标不可达时整条命令报错回滚",
            ),
        ],
        run: rich_elements::insert_embed_link,
    },
    CommandSpec {
        id: "link.open",
        title: "打开/复制/编辑/移除链接：引擎层完成状态转换，系统打开与剪贴板如实交接 desktop 层（handoff 字段）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("action", ParamKind::Text, "open（默认）/copy/edit/remove"),
            opt("url", ParamKind::Text, "action=edit 时的新链接地址"),
            opt(
                "confirmed",
                ParamKind::Bool,
                "action=open 时确认已了解安全风险并放行打开",
            ),
            opt(
                "trust",
                ParamKind::Bool,
                "action=open 且 confirmed=true 时同时加入可信白名单",
            ),
        ],
        run: rich_elements::link_open,
    },
    CommandSpec {
        id: "gantt.open",
        title: "打开或关闭甘特图视图，返回当前画布的任务行与可见列",
        effect: Effect::View,
        params: &[SHEET, ENABLED],
        run: gantt::open,
    },
    CommandSpec {
        id: "gantt.columns",
        title: "查询或设置甘特图可见列顺序",
        effect: Effect::View,
        params: &[opt(
            "columns",
            ParamKind::Json,
            "可见列名数组（title/start/due/duration/progress/priority/assignees/status/dependencies）",
        )],
        run: gantt::columns,
    },
    CommandSpec {
        id: "gantt.navigate",
        title: "在甘特图单元格网格中移动焦点或全选任务行",
        effect: Effect::Query,
        params: &[
            SHEET,
            opt("row", ParamKind::Index, "当前行号（从 0 开始）"),
            opt("column", ParamKind::Text, "当前列名"),
            opt("direction", ParamKind::Text, "移动方向：up/down/left/right"),
            opt("selectAll", ParamKind::Bool, "true 全选当前画布所有任务行"),
        ],
        run: gantt::navigate,
    },
    CommandSpec {
        id: "gantt.edit",
        title: "在甘特图中编辑任务（标题、起止日期、时长、进度、优先级、状态）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新任务标题"),
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("progress", ParamKind::Number, "进度百分比 0–100"),
            opt("priority", ParamKind::Index, "优先级 0–9"),
            opt("status", ParamKind::Text, "todo/done/cancelled"),
        ],
        run: gantt::edit,
    },
    CommandSpec {
        id: "gantt.quickEditDuration",
        title: "在甘特图中快速调整任务时长（支持绝对值或增减量，同步更新截止时间）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("duration", ParamKind::Index, "绝对时长（毫秒）"),
            opt("delta", ParamKind::Number, "时长增减量（毫秒，可为负）"),
        ],
        run: gantt::quick_edit_duration,
    },
    CommandSpec {
        id: "gantt.quickEditStart",
        title: "在甘特图中快速调整任务开始时间（支持绝对值或平移量，同步平移截止时间）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("start", ParamKind::Index, "绝对开始时间戳（毫秒）"),
            opt("delta", ParamKind::Number, "平移量（毫秒，可为负）"),
        ],
        run: gantt::quick_edit_start,
    },
    CommandSpec {
        id: "gantt.editByPanel",
        title: "通过右侧甘特图任务面板一次性编辑完整任务字段（含负责人与依赖）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新任务标题"),
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("progress", ParamKind::Number, "进度百分比 0–100"),
            opt("priority", ParamKind::Index, "优先级 0–9"),
            opt("status", ParamKind::Text, "todo/done/cancelled"),
            opt("assignees", ParamKind::Json, "负责人字符串数组"),
            opt(
                "dependencies",
                ParamKind::Json,
                "依赖对象数组 [{id, type?}]",
            ),
        ],
        run: gantt::edit_by_panel,
    },
    CommandSpec {
        id: "gantt.linkTasks",
        title: "在甘特图中串联或解除两个任务的依赖关系（FS/SS/FF/SF）",
        effect: Effect::Edit,
        params: &[
            req("from", ParamKind::Topic, "前置任务主题 ID"),
            req("to", ParamKind::Topic, "后置任务主题 ID"),
            opt("type", ParamKind::Text, "依赖类型：FS（默认）/SS/FF/SF"),
            opt("unlink", ParamKind::Bool, "true 解除串联"),
        ],
        run: gantt::link_tasks,
    },
    CommandSpec {
        id: "gantt.summaryTask",
        title: "根据后代子任务汇总计算周期与进度（拒绝已有依赖的任务）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: gantt::summary_task,
    },
    CommandSpec {
        id: "gantt.exportPdf",
        title: "将当前画布的甘特图任务排期导出为 PDF 文件",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pdf 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: gantt::export_pdf,
    },
    CommandSpec {
        id: "file.newFromTemplate",
        title: "从内置模板新建导图，或传 list=true 列出可用模板",
        effect: Effect::File,
        params: &[
            opt(
                "template",
                ParamKind::Text,
                "模板 ID，如 blank/project-plan/swot/okr 等",
            ),
            opt("title", ParamKind::Text, "可选自定义根主题与画布标题"),
            opt("list", ParamKind::Bool, "true 仅列出内置模板不替换当前文档"),
            DISCARD,
        ],
        run: file_ops::new_from_template,
    },
    CommandSpec {
        id: "file.newFromLibrary",
        title: "从内置图库新建导图，或传 list=true 列出图库条目",
        effect: Effect::File,
        params: &[
            opt(
                "item",
                ParamKind::Text,
                "图库条目 ID，如 decision-tree/study-roadmap 等",
            ),
            opt("title", ParamKind::Text, "可选自定义标题"),
            opt("list", ParamKind::Bool, "true 仅列出图库条目不替换当前文档"),
            DISCARD,
        ],
        run: file_ops::new_from_library,
    },
    CommandSpec {
        id: "file.saveLocation",
        title: "查询或设置默认保存位置（local 本机 / cloud 云端）、本机默认目录及云端持久化目录",
        effect: Effect::View,
        params: &[
            opt("location", ParamKind::Text, "local 或 cloud"),
            opt("directory", ParamKind::Path, "本机默认保存目录，空串清除"),
            opt("storeDir", ParamKind::Path, "可选云端持久化仓库目录"),
        ],
        run: file_ops::save_location,
    },
    CommandSpec {
        id: "file.fileCache",
        title: "管理本地文件缓存快照（支持磁盘持久化与崩溃恢复：list/snapshot/autoBackup/restore/clear）",
        effect: Effect::File,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/snapshot/autoBackup/restore/clear",
            ),
            opt("id", ParamKind::Text, "action=restore 时要取回的缓存 ID"),
            opt("title", ParamKind::Text, "action=snapshot 时的备份标题"),
            opt(
                "cacheDir",
                ParamKind::Path,
                "可选持久化缓存目录（写入磁盘 .xmind 与索引，支持跨重启崩溃恢复）",
            ),
            DISCARD,
        ],
        run: file_ops::file_cache,
    },
    CommandSpec {
        id: "file.setPassword",
        title: "设置、修改或移除文件密码与密码提示（可撤销，只读文件拒绝）",
        effect: Effect::Edit,
        params: &[
            opt("password", ParamKind::Text, "新密码（设置或修改时必填）"),
            opt(
                "currentPassword",
                ParamKind::Text,
                "已有密码时须提供当前密码校验",
            ),
            opt("hint", ParamKind::Text, "可选密码提示"),
            opt("remove", ParamKind::Bool, "true 移除密码保护"),
        ],
        run: file_ops::set_password,
    },
    CommandSpec {
        id: "file.openEncrypted",
        title: "打开加密或密码保护的导图文件，支持查询密码提示（hintOnly）与密码验证",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "文件路径"),
            opt("password", ParamKind::Text, "打开密码"),
            opt(
                "hintOnly",
                ParamKind::Bool,
                "true 仅查看加密状态与密码提示不替换当前文档",
            ),
            DISCARD,
        ],
        run: file_ops::open_encrypted,
    },
    CommandSpec {
        id: "file.versionHistory",
        title: "查看、创建或恢复持久化文档版本历史快照（list/create/restore）",
        effect: Effect::File,
        params: &[
            opt("action", ParamKind::Text, "list（默认）/create/restore"),
            opt("label", ParamKind::Text, "action=create 时的版本备注"),
            opt("version", ParamKind::Text, "action=restore 时的版本 ID"),
            opt(
                "docKey",
                ParamKind::Text,
                "可选文档标识键（跨会话关联版本链）",
            ),
            opt("storeDir", ParamKind::Path, "可选持久化仓库目录"),
            DISCARD,
        ],
        run: file_ops::version_history,
    },
    CommandSpec {
        id: "file.closeFile",
        title: "关闭当前文件，存在未保存或未同步修改时返回警告确认",
        effect: Effect::File,
        params: &[DISCARD],
        run: file_ops::close_file,
    },
    CommandSpec {
        id: "file.repairOpen",
        title: "尝试修复并打开损坏的导图文件，重建可恢复的主题结构",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "待修复的文件路径"), DISCARD],
        run: file_ops::repair_open,
    },
    CommandSpec {
        id: "file.openAttachment",
        title: "将主题包内附件提取保存到本地，saveAndOpen 时真实经平台层发起系统打开（macOS open / Windows start / xdg-open）并反馈启动结果，启动失败如实返回 openError；目标应用是否完成打开属系统行为无法核实时 openVerifiedInGui 恒为 false",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "附件保存目标路径"),
            opt("mode", ParamKind::Text, "saveAndOpen（默认）或 saveOnly"),
            opt("confirmed", ParamKind::Bool, "确认高危附件风险并放行打开"),
            opt("trust", ParamKind::Bool, "同时将该目标加入可信白名单"),
            opt(
                "opener",
                ParamKind::Text,
                "显式指定打开器可执行文件路径（测试/集成用），缺省按平台选择 open/start/xdg-open",
            ),
            OVERWRITE,
        ],
        run: file_ops::open_attachment,
    },
    CommandSpec {
        id: "file.securityPrompt",
        title: "检查本地文件或外部链接的安全风险并管理可信白名单",
        effect: Effect::View,
        params: &[
            opt("target", ParamKind::Text, "待检查的 URL 或本地文件路径"),
            opt("topic", ParamKind::Topic, "或指定带链接的主题 ID"),
            opt("trust", ParamKind::Bool, "true 将当前目标加入可信列表"),
            opt("clearTrusted", ParamKind::Bool, "true 清空可信列表"),
        ],
        run: import_ext::security_prompt,
    },
    CommandSpec {
        id: "import.otherMindMap",
        title: "导入其他思维导图格式（MindManager/FreeMind/OPML/MindNode/MindMaster/iThoughts/MindMeister/Lighten）为新画布",
        effect: Effect::Edit,
        params: &[
            opt("path", ParamKind::Path, "导入文件路径，与 text 二选一"),
            opt("text", ParamKind::Text, "导入文本内容，与 path 二选一"),
            opt(
                "format",
                ParamKind::Text,
                "格式名，如 freemind/opml/mindmanager/mindnode/auto",
            ),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: import_ext::import_other_mindmap,
    },
    CommandSpec {
        id: "import.textBundle",
        title: "导入 TextBundle（.textbundle 目录或 .textpack 压缩包）为新画布",
        effect: Effect::Edit,
        params: &[
            req(
                "path",
                ParamKind::Path,
                ".textbundle 目录或 .textpack 文件路径",
            ),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: import_ext::import_text_bundle,
    },
    CommandSpec {
        id: "import.word",
        title: "导入 Word（.docx）文档按标题和段落层级生成新画布",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, ".docx 文件路径"),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: import_ext::import_word,
    },
    CommandSpec {
        id: "import.customTheme",
        title: "导入自定义风格（.xtheme JSON）并可选应用到画布",
        effect: Effect::Edit,
        params: &[
            opt("path", ParamKind::Path, ".xtheme 文件路径，与 text 二选一"),
            opt("text", ParamKind::Text, "风格 JSON 字符串，与 path 二选一"),
            opt("name", ParamKind::Text, "风格名称"),
            opt("apply", ParamKind::Bool, "是否立即应用到画布，默认 true"),
            SHEET,
        ],
        run: import_ext::import_custom_theme,
    },
    CommandSpec {
        id: "import.template",
        title: "导入 Xmind 模板文件（.xmt/.xmind）的全部画布到当前文档",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, "模板文件路径"),
            opt("title", ParamKind::Text, "覆盖第一张导入画布的名称"),
        ],
        run: import_ext::import_template,
    },
    CommandSpec {
        id: "import.dragFile",
        title: "拖入本地文件在父主题下新建带文件链接/附件元数据的子主题",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            req("path", ParamKind::Path, "拖入的本地文件路径"),
            opt("mode", ParamKind::Text, "link（默认）或 attachment"),
            opt("title", ParamKind::Text, "子主题标题，默认文件名"),
        ],
        run: import_ext::drag_file,
    },
    CommandSpec {
        id: "import.dragFolder",
        title: "拖入本地文件夹在父主题下新建带文件夹链接的子主题",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            req("path", ParamKind::Path, "拖入的本地文件夹路径"),
            opt("title", ParamKind::Text, "子主题标题，默认文件夹名"),
        ],
        run: import_ext::drag_folder,
    },
    CommandSpec {
        id: "import.pasteContent",
        title: "粘贴外部缩进文本或图片在父主题下生成主题子树",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            opt("text", ParamKind::Text, "多行缩进文本或列表"),
            opt("image", ParamKind::Text, "图片资源地址或路径"),
        ],
        run: import_ext::paste_content,
    },
    CommandSpec {
        id: "export.customTheme",
        title: "将指定画布风格导出为 .xtheme 文件",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xtheme 文件路径"),
            opt("title", ParamKind::Text, "导出的风格标题"),
            SHEET,
            OVERWRITE,
        ],
        run: import_ext::export_custom_theme,
    },
    CommandSpec {
        id: "export.image.content",
        title: "查询或设置图片导出内容范围（currentSheet/allSheets/branch）",
        effect: Effect::View,
        params: &[opt(
            "content",
            ParamKind::Text,
            "currentSheet（默认）、allSheets 或 branch",
        )],
        run: export_edit_ext::image_content,
    },
    CommandSpec {
        id: "export.image.branding",
        title: "开关图片导出品牌标识并设置标识文字与位置",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("text", ParamKind::Text, "品牌文字"),
            opt(
                "position",
                ParamKind::Text,
                "bottomRight（默认）/bottomLeft/bottomCenter",
            ),
        ],
        run: export_edit_ext::image_branding,
    },
    CommandSpec {
        id: "export.image.splitByMainBranch",
        title: "按主分支将当前画布拆分为多张独立图片导出到目录",
        effect: Effect::File,
        params: &[
            req("directory", ParamKind::Path, "输出目录路径"),
            opt("format", ParamKind::Text, "png（默认）、jpeg 或 svg"),
            SHEET,
            OVERWRITE,
        ],
        run: export_edit_ext::split_by_main_branch,
    },
    CommandSpec {
        id: "export.removeWatermark",
        title: "开关导出时移除画布水印",
        effect: Effect::View,
        params: &[ENABLED, SHEET],
        run: export_edit_ext::remove_watermark,
    },
    CommandSpec {
        id: "export.branch",
        title: "将指定主题及其子树单独导出为图片（png/jpeg/svg）或文本（markdown/opml）",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径"),
            opt("format", ParamKind::Text, "png/jpeg/svg/markdown/opml"),
            OVERWRITE,
        ],
        run: export_edit_ext::export_branch,
    },
    CommandSpec {
        id: "export.zone",
        title: "将指定专区按边界裁切导出为 png/jpeg/svg 图片或 pdf/docx/xlsx/pptx/markdown 文档",
        effect: Effect::File,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            req("path", ParamKind::Path, "输出图片路径"),
            opt("format", ParamKind::Text, "png/jpeg/svg"),
            OVERWRITE,
        ],
        run: export_edit_ext::export_zone,
    },
    CommandSpec {
        id: "export.copyAsImage",
        title: "将画布或指定分支渲染为内存图片（base64 dataUrl）供复制",
        effect: Effect::View,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选分支主题 ID，省略渲染整张画布",
            ),
            opt("format", ParamKind::Text, "png（默认）或 svg"),
            SHEET,
            opt(
                "clipboard",
                ParamKind::Bool,
                "true 时尝试把 PNG 写入系统剪贴板（macOS 经 osascript），结果如实回报",
            ),
        ],
        run: export_edit_ext::copy_as_image,
    },
    CommandSpec {
        id: "edit.spellCheck",
        title: "拼写检查：扫描建议（编辑距离候选）、学习拼写与忽略持久化、系统词典如实回报；传 fix=true 自动修正（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选单个主题 ID，省略检查整张画布",
            ),
            opt("fix", ParamKind::Bool, "true 自动修正发现的问题"),
            opt(
                "action",
                ParamKind::Text,
                "check（默认）/learn/ignore/resetLearning",
            ),
            opt("word", ParamKind::Text, "learn/ignore：目标单词"),
            SHEET,
        ],
        run: edit_ext::spell_check,
    },
    CommandSpec {
        id: "edit.dictation",
        title: "将听写文本写入主题（append/replace/child/note，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("text", ParamKind::Text, "听写文本内容"),
            opt("mode", ParamKind::Text, "append（默认）/replace/child/note"),
        ],
        run: edit_ext::dictation,
    },
    CommandSpec {
        id: "edit.writingTools",
        title: "对主题标题或笔记应用写作工具转换（proofread/concise/titleCase/upper/lower/bullets/trim）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "mode",
                ParamKind::Text,
                "proofread/concise/titleCase/upper/lower/bullets/trim",
            ),
            opt("target", ParamKind::Text, "title（默认）或 note"),
        ],
        run: edit_ext::writing_tools,
    },
    CommandSpec {
        id: "edit.autofill",
        title: "自动填充：缺省为序列填充（数字/字母/星期/月份/季度）；action 驱动系统资料语义——saveProfile/fill/capabilities/clearProfiles，联系人等资料存偏好持久化，密码/信用卡类默认拒绝（敏感资料须显式 allowSecrets），平台系统授权接口接通前如实回报不可用",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "种子主题 ID：序列填充与 fill 必填，profile 管理不需要",
            ),
            opt("count", ParamKind::Index, "序列填充：生成数量 1–50，默认 3"),
            opt(
                "pattern",
                ParamKind::Text,
                "序列填充：auto（默认）/number/alpha/weekday/month/quarter",
            ),
            opt(
                "target",
                ParamKind::Text,
                "序列填充：children（默认）或 siblings",
            ),
            opt(
                "action",
                ParamKind::Text,
                "资料填充：saveProfile/fill/capabilities/clearProfiles",
            ),
            opt(
                "profile",
                ParamKind::Json,
                "saveProfile：含 kind 的资料对象",
            ),
            opt("profileKind", ParamKind::Text, "fill：资料类别"),
            opt(
                "allowSecrets",
                ParamKind::Bool,
                "显式选择加入后才允许存取密码/信用卡类敏感资料",
            ),
        ],
        run: edit_ext::autofill,
    },
    CommandSpec {
        id: "link.refresh",
        title: "刷新链接内容：fetch:true 时真实重新抓取网页并把标题/描述/预览图写入 linkPreview 扩展（预览图打包进文件包）；目标不可达明确报错，可撤销",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "fetch",
                ParamKind::Bool,
                "网页链接是否真实发起 HTTP 抓取，默认 false 时仅校验可达性",
            ),
        ],
        run: media_elements::link_refresh,
    },
    CommandSpec {
        id: "insert.attachment",
        title: "向主题插入附件引用与元数据（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "本地文件路径，与 name 二选一"),
            opt("name", ParamKind::Text, "虚拟附件文件名，与 path 二选一"),
            opt("content", ParamKind::Text, "可选文本内容用于计算大小"),
        ],
        run: media_elements::insert_attachment,
    },
    CommandSpec {
        id: "insert.audioNote",
        title: "向主题插入语音备注（org.xmind.ui.audionotes，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "可选本地音频文件路径"),
            opt("title", ParamKind::Text, "语音备注标题，默认「语音备注」"),
            opt("durationMs", ParamKind::Index, "时长毫秒数，默认 5000"),
        ],
        run: media_elements::insert_audio_note,
    },
    CommandSpec {
        id: "audio.play",
        title: "控制语音备注播放：引擎层真实校验包内音频资源并解析格式与真实时长（wav/mp3/m4a/ogg/flac），维护播放/暂停/停止/位置状态；真实音频输出属系统层，返回 playbackHandoff 如实汇报边界",
        effect: Effect::View,
        params: &[
            TOPIC,
            opt("action", ParamKind::Text, "play（默认）/pause/stop/status"),
            opt("speed", ParamKind::Number, "播放倍速 0.5–2.0，默认 1.0"),
            opt(
                "positionMs",
                ParamKind::Number,
                "播放位置毫秒；pause 时未给则保持上次位置，stop 归零",
            ),
        ],
        run: media_elements::audio_play,
    },
    CommandSpec {
        id: "marker.custom",
        title: "自定义标记管理：import 导入 png/jpg/svg/xrb 真实打包进文件包并登记 customMarkerGroups，apply 应用（组内互斥），createGroup/renameGroup/deleteGroup/move 管理分组；无 action 时按 name+color 生成程序化矢量徽标并应用（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "apply 或无 action 形态下的目标主题",
            ),
            opt("sheet", ParamKind::Sheet, "分组操作的画布，默认第一张"),
            opt(
                "action",
                ParamKind::Text,
                "import/apply/createGroup/renameGroup/deleteGroup/move/list；省略时为兼容形态：按 name+color 定义并应用",
            ),
            opt(
                "path",
                ParamKind::Path,
                "import：png/jpg/svg/xrb 图片路径，字节真实打包",
            ),
            opt("name", ParamKind::Text, "标记显示名（缺省取文件名）"),
            opt(
                "id",
                ParamKind::Text,
                "自定义标记 ID，缺省按名称生成 custom-<slug>",
            ),
            opt(
                "group",
                ParamKind::Text,
                "import/createGroup/renameGroup/deleteGroup 的分组名，默认 custom",
            ),
            opt("newName", ParamKind::Text, "renameGroup 的新分组名"),
            opt("toGroup", ParamKind::Text, "move 的目标分组"),
            opt("markerId", ParamKind::Text, "apply/move 的标记 ID"),
            opt(
                "force",
                ParamKind::Bool,
                "deleteGroup：标记仍被引用时确认删除并清除引用",
            ),
            opt(
                "overwrite",
                ParamKind::Bool,
                "import：同名标记已存在时确认覆盖",
            ),
            opt(
                "color",
                ParamKind::Text,
                "兼容形态：程序化徽标颜色，默认 #4F46E5",
            ),
        ],
        run: media_elements::marker_custom,
    },
    CommandSpec {
        id: "marker.legend",
        title: "画布标记图例：真实统计画布使用的标记及次数生成条目（entries），enabled 显隐，x/y 移动位置，marker+description 写说明；导出绘制属渲染层接线并在 renderHandoff 如实汇报（可撤销）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            ENABLED,
            opt("x", ParamKind::Number, "图例横坐标（与 y 任一给出即移动）"),
            opt("y", ParamKind::Number, "图例纵坐标"),
            opt("marker", ParamKind::Text, "可选标记 ID，用于写入说明"),
            opt("description", ParamKind::Text, "与 marker 同传的图例说明"),
        ],
        run: media_elements::marker_legend,
    },
    CommandSpec {
        id: "insert.sticker",
        title: "向主题插入内置贴纸（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("sticker", ParamKind::Text, "贴纸 ID"),
            opt("width", ParamKind::Index, "宽度，默认 64"),
            opt("height", ParamKind::Index, "高度，默认 64"),
        ],
        run: media_elements::insert_sticker,
    },
    CommandSpec {
        id: "insert.illustration",
        title: "向主题插入内置插画（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("illustration", ParamKind::Text, "插画 ID"),
            opt("width", ParamKind::Index, "宽度，默认 160"),
            opt("height", ParamKind::Index, "高度，默认 120"),
        ],
        run: media_elements::insert_illustration,
    },
    CommandSpec {
        id: "insert.localImage",
        title: "向主题插入本地图片（png/jpg/jpeg/svg/gif/webp，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "本地图片路径"),
            opt("width", ParamKind::Index, "可选显示宽度"),
            opt("height", ParamKind::Index, "可选显示高度"),
        ],
        run: media_elements::insert_local_image,
    },
    CommandSpec {
        id: "image.change",
        title: "替换主题图片资源：真实读字节、校验格式、打包进文件包并更新引用；尺寸缺省自动取真实解码尺寸；旧资源按数据不丢原则保留（拒绝公式渲染图，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "新本地图片路径，与 src 二选一"),
            opt("src", ParamKind::Text, "新图片资源地址，与 path 二选一"),
            opt("width", ParamKind::Index, "可选新宽度"),
            opt("height", ParamKind::Index, "可选新高度"),
        ],
        run: link_image::image_change,
    },
    CommandSpec {
        id: "insert.webVideo",
        title: "嵌入网页视频：真实抓取 og:video 播放入口与缩略图并打包进文件包，离线目标明确报错（fetch:false 显式离线插入），可撤销",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("url", ParamKind::Text, "http:// 或 https:// 视频网址"),
            opt("width", ParamKind::Index, "播放器宽度，默认 560"),
            opt("height", ParamKind::Index, "播放器高度，默认 315"),
            opt("autoplay", ParamKind::Bool, "是否自动播放，默认 false"),
            opt(
                "thumbnail",
                ParamKind::Text,
                "可选手动缩略图地址（优先于 og:image）",
            ),
            opt(
                "fetch",
                ParamKind::Bool,
                "是否真实抓取视频元数据与缩略图，默认 true；目标不可达时整条命令报错回滚",
            ),
        ],
        run: rich_elements::insert_web_video,
    },
    CommandSpec {
        id: "outline.insertElements",
        title: "在大纲视图中向主题插入笔记/标签/待办/任务/链接/附件/语音/标记/图片/方程（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "kind",
                ParamKind::Text,
                "note/label/todo/task/webLink/topicLink/attachment/audioNote/marker/image/equation",
            ),
            opt("value", ParamKind::Text, "元素内容或目标标识"),
        ],
        run: tools_ext::outline_insert_elements,
    },
    CommandSpec {
        id: "pitch.presenterView",
        title: "开关演说者视图并返回当前页、下一页及演讲备注",
        effect: Effect::View,
        params: &[
            ENABLED,
            SHEET,
            opt("slide", ParamKind::Index, "指定预览幻灯片序号"),
        ],
        run: tools_ext::pitch_presenter_view,
    },
    CommandSpec {
        id: "pitch.preview",
        title: "生成当前画布的演说模式幻灯片预览列表",
        effect: Effect::View,
        params: &[SHEET, opt("limit", ParamKind::Index, "最多返回的幻灯片数")],
        run: tools_ext::pitch_preview,
    },
    CommandSpec {
        id: "pitch.video",
        title: "导出演说视频分镜包到指定路径",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出文件路径"),
            SHEET,
            opt(
                "secondsPerSlide",
                ParamKind::Index,
                "每页停留秒数 1–60，默认 4",
            ),
            opt("fps", ParamKind::Index, "帧率 1–60，默认 30"),
            OVERWRITE,
        ],
        run: tools_ext::pitch_video,
    },
    CommandSpec {
        id: "gantt.exportImage",
        title: "将当前画布的甘特图导出为 PNG/JPEG/SVG 图片",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出图片路径"),
            opt("format", ParamKind::Text, "png/jpeg/svg"),
            SHEET,
            OVERWRITE,
        ],
        run: tools_ext::gantt_export_image,
    },
    CommandSpec {
        id: "tools.mapShot",
        title: "使用画框、长宽比与阴影参数截取导图（Map Shot）并可选保存",
        effect: Effect::File,
        params: &[
            SHEET,
            opt("path", ParamKind::Path, "可选保存 .png 路径"),
            opt("frame", ParamKind::Text, "none/small/medium/large"),
            opt("aspectRatio", ParamKind::Text, "auto/1:1/4:3/16:9/3:4/9:16"),
            opt("shadow", ParamKind::Bool, "是否启用阴影，默认 true"),
            opt("copy", ParamKind::Bool, "是否标记为复制到剪贴板"),
            OVERWRITE,
        ],
        run: tools_ext::map_shot,
    },
    CommandSpec {
        id: "tools.mergeFiles",
        title: "合并多个 .xmind 文件为多张画布或合并到当前画布，可选生成目录画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            req("paths", ParamKind::Json, "待合并的 .xmind 文件路径数组"),
            opt("mode", ParamKind::Text, "sheets（默认）或 currentSheet"),
            opt(
                "createToc",
                ParamKind::Bool,
                "mode=sheets 时是否生成目录画布",
            ),
            SHEET,
        ],
        run: tools_ext::merge_files,
    },
    CommandSpec {
        id: "tools.dataMasking",
        title: "对敏感信息或全文进行隐私打码（支持输出独立脱敏 .xmind 文件，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "可选单个分支主题 ID"),
            opt(
                "level",
                ParamKind::Text,
                "sensitive（默认，邮箱/数字脱敏）或 strict（全文打码）",
            ),
            opt(
                "inPlace",
                ParamKind::Bool,
                "true 原地脱敏，默认 false 生成脱敏副本",
            ),
            opt(
                "path",
                ParamKind::Path,
                "可选：直接输出为独立的脱敏 .xmind 文件（不含原明文画布与敏感附件）",
            ),
            opt("overwrite", ParamKind::Bool, "输出路径已存在时是否允许覆盖"),
            SHEET,
        ],
        run: tools_ext::data_masking,
    },
    CommandSpec {
        id: "tools.quickEntry",
        title: "通过快捷输入将多行内容快速追加为子主题（可撤销）",
        effect: Effect::Edit,
        params: &[
            req(
                "text",
                ParamKind::Text,
                "快速记录的文本（按行拆分生成主题）",
            ),
            opt(
                "parent",
                ParamKind::Topic,
                "目标父主题，默认当前画布中心主题",
            ),
            SHEET,
        ],
        run: theme_ext::quick_entry,
    },
    CommandSpec {
        id: "theme.skeleton",
        title: "应用内置骨架（含手绘骨架，可撤销）",
        effect: Effect::Edit,
        params: &[
            req(
                "skeleton",
                ParamKind::Text,
                "骨架名，如 mindMap-classic/mindMap-handDrawn/logic-right/org-down 等",
            ),
            SHEET,
        ],
        run: theme_ext::theme_skeleton,
    },
    CommandSpec {
        id: "theme.colorTheme",
        title: "应用内置或自定义配色方案到画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            req(
                "id",
                ParamKind::Text,
                "配色方案 ID（bay/mist/clay 或自定义 ID）",
            ),
            SHEET,
        ],
        run: theme_ext::theme_color_theme,
    },
    CommandSpec {
        id: "theme.smartColorTheme",
        title: "根据主色种子自动生成智能配色方案并应用到画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("seed", ParamKind::Text, "#RRGGBB 主色，默认 #2563EB"),
            SHEET,
        ],
        run: theme_ext::theme_smart_color_theme,
    },
    CommandSpec {
        id: "theme.createColorTheme",
        title: "新建或编辑 6 色自定义配色方案",
        effect: Effect::View,
        params: &[
            req("name", ParamKind::Text, "配色方案名称"),
            req("colors", ParamKind::Json, "6 个 #RRGGBB 颜色组成的数组"),
            opt("id", ParamKind::Text, "可选已有 ID，用于编辑覆盖"),
        ],
        run: theme_ext::theme_create_color_theme,
    },
    CommandSpec {
        id: "theme.favoriteColor",
        title: "收藏或取消收藏配色方案",
        effect: Effect::View,
        params: &[req("id", ParamKind::Text, "配色方案 ID"), ENABLED],
        run: theme_ext::theme_favorite_color,
    },
    CommandSpec {
        id: "theme.customTheme",
        title: "创建或更新自定义风格并可选应用到当前画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            req("name", ParamKind::Text, "自定义风格名称"),
            opt("id", ParamKind::Text, "可选风格 ID"),
            opt("background", ParamKind::Text, "画布背景色，默认 #FFFFFF"),
            opt("primaryColor", ParamKind::Text, "主色，默认 #2563EB"),
            opt(
                "apply",
                ParamKind::Bool,
                "是否立即应用到当前画布，默认 true",
            ),
            SHEET,
        ],
        run: theme_ext::theme_custom_theme,
    },
    CommandSpec {
        id: "theme.createFromCurrent",
        title: "基于当前画布的风格创建新的自定义风格快照",
        effect: Effect::View,
        params: &[opt("name", ParamKind::Text, "自定义风格名称"), SHEET],
        run: theme_ext::theme_create_from_current,
    },
    CommandSpec {
        id: "theme.customList",
        title: "列出已保存的自定义风格，或按 applyId 切换到指定风格（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("applyId", ParamKind::Text, "可选要应用的自定义风格 ID"),
            SHEET,
        ],
        run: theme_ext::theme_custom_list,
    },
    CommandSpec {
        id: "theme.themeEditor.preview",
        title: "设置风格编辑器预览类别（topic/boundary/relationship/summary/map）与预览属性",
        effect: Effect::View,
        params: &[
            opt(
                "category",
                ParamKind::Text,
                "topic（默认）/boundary/relationship/summary/map",
            ),
            ENABLED,
            opt("properties", ParamKind::Json, "预览样式属性对象"),
        ],
        run: theme_ext::theme_editor_preview,
    },
    CommandSpec {
        id: "theme.defaultForNew",
        title: "设置或切换新建文档时使用上次的骨架与配色",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("skeleton", ParamKind::Text, "记录的默认骨架名"),
            opt("colorTheme", ParamKind::Text, "记录的默认配色方案 ID"),
        ],
        run: structure_ext::theme_default_for_new,
    },
    CommandSpec {
        id: "structure.treeTable",
        title: "将主题结构切换为树型表格（leftTitle/topTitle/rightTitle/bottomTitle，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "leftTitle（默认）/topTitle/rightTitle/bottomTitle",
            ),
            SHEET,
        ],
        run: structure_ext::structure_tree_table,
    },
    CommandSpec {
        id: "structure.matrix",
        title: "将主题结构切换为矩阵图（row/column，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "row（默认）或 column"),
            SHEET,
        ],
        run: structure_ext::structure_matrix,
    },
    CommandSpec {
        id: "structure.grid",
        title: "将主题结构切换为网格（standard/brainstorming，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "standard（默认）或 brainstorming",
            ),
            SHEET,
        ],
        run: structure_ext::structure_grid,
    },
    CommandSpec {
        id: "structure.mindMap",
        title: "将主题结构切换为思维导图（balanced/clockwise/anticlockwise/unbalanced/unbalancedSymmetric，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "clockwise（默认）/balanced/anticlockwise/unbalanced/unbalancedSymmetric",
            ),
            SHEET,
        ],
        run: structure_ext::structure_mind_map,
    },
    CommandSpec {
        id: "structure.logic",
        title: "将主题结构切换为逻辑图（right/left，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "right（默认）或 left"),
            SHEET,
        ],
        run: structure_ext::structure_logic,
    },
    CommandSpec {
        id: "structure.brace",
        title: "将主题结构切换为括号图（right/left，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "right（默认）或 left"),
            SHEET,
        ],
        run: structure_ext::structure_brace,
    },
    CommandSpec {
        id: "structure.org",
        title: "将主题结构切换为组织结构图（down/up，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "down（默认）或 up"),
            SHEET,
        ],
        run: structure_ext::structure_org,
    },
    CommandSpec {
        id: "structure.tree",
        title: "将主题结构切换为树形图（right/left/branchAlignedLeft/branchAlignedRight 及 Btt 变体，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "right（默认）/left/rightBtt/leftBtt/branchAlignedLeft/branchAlignedRight/branchAlignedLeftBtt/branchAlignedRightBtt",
            ),
            SHEET,
        ],
        run: structure_ext::structure_tree,
    },
    CommandSpec {
        id: "structure.timeline",
        title: "将主题结构切换为时间轴（horizontal/horizontalRtl/horizontalUp/horizontalDown/sidedHorizontal/vertical 等，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "horizontal（默认）/horizontalRtl/horizontalUp/horizontalDown/sidedHorizontal/sidedHorizontalRtl/vertical/verticalBtt/throughVertical/throughVerticalBtt/throughSymmetricVertical/throughSymmetricVerticalBtt",
            ),
            SHEET,
        ],
        run: structure_ext::structure_timeline,
    },
    CommandSpec {
        id: "structure.fishbone",
        title: "将主题结构切换为鱼骨图（leftHeaded/rightHeaded，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "leftHeaded（默认）或 rightHeaded",
            ),
            SHEET,
        ],
        run: view_select_ext::structure_fishbone,
    },
    CommandSpec {
        id: "select.boundaries",
        title: "选择画布内全部外框并写入可操作画布选区状态，返回外框 ID、宿主主题 topics、父主题与范围",
        effect: Effect::View,
        params: &[SHEET],
        run: view_select_ext::select_boundaries,
    },
    CommandSpec {
        id: "select.equations",
        title: "选择画布内全部含数学方程的主题并写入可操作画布选区状态（供桌面联动高亮与多选命令）",
        effect: Effect::View,
        params: &[SHEET],
        run: view_select_ext::select_equations,
    },
    CommandSpec {
        id: "view.filter",
        title: "按标签、标记或任务状态过滤高亮画布主题，clear=true 清除过滤",
        effect: Effect::View,
        params: &[
            SHEET,
            opt("label", ParamKind::Text, "标签文字精确匹配"),
            opt("marker", ParamKind::Text, "标记 ID 精确匹配"),
            opt("taskStatus", ParamKind::Text, "todo/done/cancelled/any"),
            opt("clear", ParamKind::Bool, "true 清除当前过滤"),
        ],
        run: view_select_ext::view_filter,
    },
    CommandSpec {
        id: "view.formatPanel.pitch",
        title: "显示或隐藏右侧演说格式面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::format_panel_pitch,
    },
    CommandSpec {
        id: "view.formatPanel.skeleton",
        title: "显示或隐藏右侧骨架格式面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::format_panel_skeleton,
    },
    CommandSpec {
        id: "view.stickerPanel",
        title: "显示或隐藏右侧贴纸面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::sticker_panel,
    },
    CommandSpec {
        id: "view.illustrationPanel",
        title: "显示或隐藏右侧插画面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::illustration_panel,
    },
    CommandSpec {
        id: "home.templates",
        title: "浏览或按分类/关键词筛选主页模板库",
        effect: Effect::View,
        params: &[
            opt("category", ParamKind::Text, "按模板分类过滤"),
            opt("query", ParamKind::Text, "按关键词模糊搜索"),
        ],
        run: view_select_ext::home_templates,
    },
    CommandSpec {
        id: "home.library",
        title: "浏览或按分类/关键词筛选主页图库",
        effect: Effect::View,
        params: &[
            opt("category", ParamKind::Text, "按图库分类过滤"),
            opt("query", ParamKind::Text, "按关键词模糊搜索"),
        ],
        run: view_select_ext::home_library,
    },
    CommandSpec {
        id: "window.tile",
        title: "设置系统窗口填充/居中/平铺布局模式",
        effect: Effect::View,
        params: &[opt(
            "mode",
            ParamKind::Text,
            "fill（默认）/center/left/right/top/bottom/topLeft/topRight/bottomLeft/bottomRight/fullScreenLeft/fullScreenRight/reset",
        )],
        run: window_pref_ext::window_tile,
    },
    CommandSpec {
        id: "window.mergeAll",
        title: "合并所有窗口为标签页并显示标签页栏",
        effect: Effect::View,
        params: &[],
        run: window_pref_ext::window_merge_all,
    },
    CommandSpec {
        id: "window.switch",
        title: "按序号或方向（next/prev）切换窗口/标签页",
        effect: Effect::View,
        params: &[
            opt("index", ParamKind::Index, "目标窗口/标签序号"),
            opt("direction", ParamKind::Text, "next（默认）或 prev"),
        ],
        run: window_pref_ext::window_switch,
    },
    CommandSpec {
        id: "window.tabMenu",
        title: "执行标签页菜单操作：close（关闭）、closeOthers（关闭其他）或 moveToNewWindow（移到新窗口）",
        effect: Effect::View,
        params: &[
            req(
                "action",
                ParamKind::Text,
                "close/closeOthers/moveToNewWindow",
            ),
            opt("index", ParamKind::Index, "可选目标标签页序号"),
            DISCARD,
        ],
        run: window_pref_ext::window_tab_menu,
    },
    CommandSpec {
        id: "app.openQuickEntry",
        title: "打开或关闭全局快捷输入小窗状态，可选携带初始草稿",
        effect: Effect::View,
        params: &[ENABLED, opt("draft", ParamKind::Text, "初始草稿文本")],
        run: window_pref_ext::app_open_quick_entry,
    },
    CommandSpec {
        id: "pref.toolbarEffect",
        title: "设置工具栏按钮效果（glass 玻璃 / blur 模糊）",
        effect: Effect::View,
        params: &[req("effect", ParamKind::Text, "glass 或 blur")],
        run: window_pref_ext::pref_toolbar_effect,
    },
    CommandSpec {
        id: "pref.language",
        title: "设置应用界面语言（支持 15 种语言及 auto）",
        effect: Effect::View,
        params: &[req(
            "language",
            ParamKind::Text,
            "auto/zh-CN/zh-TW/en/ja/ko/de/fr/es/pt/ru/it/nl/th/vi/id",
        )],
        run: window_pref_ext::pref_language,
    },
    CommandSpec {
        id: "pref.weekStart",
        title: "设置一周开始于（system/sunday..saturday）",
        effect: Effect::View,
        params: &[req(
            "day",
            ParamKind::Text,
            "system/sunday/monday/tuesday/wednesday/thursday/friday/saturday",
        )],
        run: window_pref_ext::pref_week_start,
    },
    CommandSpec {
        id: "pref.autoOpenAgent",
        title: "设置打开文件时是否自动显示智能体面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: window_pref_ext::pref_auto_open_agent,
    },
    CommandSpec {
        id: "pref.spellCheck",
        title: "设置键入时是否检查拼写",
        effect: Effect::View,
        params: &[ENABLED],
        run: window_pref_ext::pref_spell_check,
    },
    CommandSpec {
        id: "pref.quickEntryAtLogin",
        title: "设置登录系统后是否自动启动快捷输入",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_quick_entry_at_login,
    },
    CommandSpec {
        id: "pref.autoUpdate",
        title: "设置是否自动安装应用更新",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_auto_update,
    },
    CommandSpec {
        id: "pref.usageStats",
        title: "设置是否自动发送使用统计",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_usage_stats,
    },
    CommandSpec {
        id: "pref.lastTheme",
        title: "设置新建空白导图是否使用上次的骨架和配色",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_last_theme,
    },
    CommandSpec {
        id: "pref.cjkFont",
        title: "设置默认中日韩字体，空串或省略恢复系统默认",
        effect: Effect::View,
        params: &[opt("font", ParamKind::Text, "字体名称，空串清除")],
        run: prefs_ext::pref_cjk_font,
    },
    CommandSpec {
        id: "pref.shareItems",
        title: "设置分享菜单项显示/隐藏及印象笔记连接状态",
        effect: Effect::View,
        params: &[
            opt("items", ParamKind::Json, "启用的分享项字符串数组"),
            opt("toggle", ParamKind::Text, "切换单个分享项的显隐"),
            opt("evernoteConnected", ParamKind::Bool, "印象笔记连接状态"),
        ],
        run: prefs_ext::pref_share_items,
    },
    CommandSpec {
        id: "pref.calendars",
        title: "管理项目日历（list/create/duplicate/rename/delete/setWorkingDays/setExceptions）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/create/duplicate/rename/delete/setWorkingDays/setExceptions",
            ),
            opt("id", ParamKind::Text, "日历 ID"),
            opt("name", ParamKind::Text, "日历名称"),
            opt("workingDays", ParamKind::Json, "周工作日 0–6 整数数组"),
            opt("exceptions", ParamKind::Json, "例外日期规则数组"),
        ],
        run: prefs_ext::pref_calendars,
    },
    CommandSpec {
        id: "pref.shortcuts",
        title: "管理自定义快捷键（list/search/set/reset/resetAll，带冲突检测）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/search/set/reset/resetAll",
            ),
            opt("query", ParamKind::Text, "搜索关键词"),
            opt("command", ParamKind::Text, "命令 ID"),
            opt("shortcut", ParamKind::Text, "快捷键字符串"),
        ],
        run: prefs_ext::pref_shortcuts,
    },
    CommandSpec {
        id: "pref.watermark",
        title: "设置在文件中是否显示水印",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_watermark,
    },
    CommandSpec {
        id: "pref.themeChangeAction",
        title: "设置修改风格时的处理方式（overwrite 覆盖 / keepCustom 保留自定义 / ask 每次询问）",
        effect: Effect::View,
        params: &[req("action", ParamKind::Text, "overwrite/keepCustom/ask")],
        run: prefs_ext::pref_theme_change_action,
    },
    CommandSpec {
        id: "app.upgrade",
        title: "打开或配置升级与购买窗口状态（free/pro/proPlus/team）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("plan", ParamKind::Text, "free/pro/proPlus/team，默认 pro"),
            opt(
                "billing",
                ParamKind::Text,
                "monthly/yearly/lifetime，默认 yearly",
            ),
        ],
        run: app_ext::app_upgrade,
    },
    CommandSpec {
        id: "app.subscriptionInfo",
        title: "查询当前订阅方案与权益信息",
        effect: Effect::Query,
        params: &[],
        run: app_ext::app_subscription_info,
    },
    CommandSpec {
        id: "app.licenseInfo",
        title: "查询当前授权序列号与激活状态",
        effect: Effect::Query,
        params: &[],
        run: app_ext::app_license_info,
    },
    CommandSpec {
        id: "app.enterLicense",
        title: "输入或移除授权序列号（支持 HMAC-SHA256 离线验签与自托管 HTTP 验签）",
        effect: Effect::View,
        params: &[
            opt(
                "key",
                ParamKind::Text,
                "授权序列号（MM-<PLAN>-<SERIAL>-<HMAC> 支持密码学验签）",
            ),
            opt(
                "plan",
                ParamKind::Text,
                "授权方案：pro（默认）/proPlus/team",
            ),
            opt("holder", ParamKind::Text, "可选授权持有人"),
            opt("remove", ParamKind::Bool, "true 移除当前授权"),
            opt(
                "requireVerified",
                ParamKind::Bool,
                "true 时强制要求验签通过",
            ),
            opt("secretEnv", ParamKind::Text, "可选离线验签密钥环境变量名"),
            opt("endpoint", ParamKind::Text, "可选自托管 HTTP 验签端点"),
        ],
        run: app_ext::app_enter_license,
    },
    CommandSpec {
        id: "app.checkForUpdates",
        title: "检查应用更新（支持真实更新清单 URL/文件 SemVer 比较与失败检测）",
        effect: Effect::View,
        params: &[
            opt("channel", ParamKind::Text, "stable（默认）或 beta"),
            opt(
                "manifestUrl",
                ParamKind::Text,
                "可选远端更新清单 HTTP/HTTPS URL",
            ),
            opt(
                "manifestPath",
                ParamKind::Path,
                "可选本地更新清单 JSON 路径",
            ),
        ],
        run: app_ext::app_check_for_updates,
    },
    CommandSpec {
        id: "app.hide",
        title: "隐藏当前应用窗口",
        effect: Effect::View,
        params: &[ENABLED],
        run: app_ext::app_hide,
    },
    CommandSpec {
        id: "app.hideOthers",
        title: "隐藏其他应用窗口",
        effect: Effect::View,
        params: &[ENABLED],
        run: app_ext::app_hide_others,
    },
    CommandSpec {
        id: "app.showAll",
        title: "显示全部窗口并取消隐藏与最小化状态",
        effect: Effect::View,
        params: &[],
        run: app_ext::app_show_all,
    },
    CommandSpec {
        id: "app.quitKeepWindows",
        title: "退出并保留当前窗口以便下次启动恢复",
        effect: Effect::View,
        params: &[],
        run: app_ext::app_quit_keep_windows,
    },
    CommandSpec {
        id: "app.closeAllWindows",
        title: "关闭所有打开的窗口与标签页，存在未保存修改时须确认",
        effect: Effect::View,
        params: &[DISCARD],
        run: app_ext::app_close_all_windows,
    },
    CommandSpec {
        id: "app.rateUs",
        title: "提交应用星级评价与评语，或记录稍后提醒状态",
        effect: Effect::View,
        params: &[
            opt("rating", ParamKind::Index, "评分 1–5"),
            opt("comment", ParamKind::Text, "评价内容"),
            opt("dismiss", ParamKind::Bool, "true 稍后提醒/不再提示"),
        ],
        run: print_ext::app_rate_us,
    },
    CommandSpec {
        id: "print.map",
        title: "打印当前画布或当前文件全部画布，可选输出可打印 PDF 文件",
        effect: Effect::File,
        params: &[
            opt("scope", ParamKind::Text, "current（默认）或 all"),
            SHEET,
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_map,
    },
    CommandSpec {
        id: "print.printer",
        title: "选择打印机、份数与双面打印模式",
        effect: Effect::View,
        params: &[
            opt("printer", ParamKind::Text, "打印机名称"),
            opt("copies", ParamKind::Index, "打印份数 1–999"),
            opt("duplex", ParamKind::Text, "none/longEdge/shortEdge"),
        ],
        run: print_ext::print_printer,
    },
    CommandSpec {
        id: "print.pageSize",
        title: "设置打印页面尺寸、方向与页边距",
        effect: Effect::View,
        params: &[
            opt("size", ParamKind::Text, "A3/A4/A5/Letter/Legal/Tabloid/B5"),
            opt("orientation", ParamKind::Text, "portrait 或 landscape"),
            opt("margins", ParamKind::Text, "none/narrow/normal/wide"),
        ],
        run: print_ext::print_page_size,
    },
    CommandSpec {
        id: "print.scale",
        title: "设置打印缩放模式（fit/actual/custom）与自定义百分比",
        effect: Effect::View,
        params: &[
            opt("mode", ParamKind::Text, "fit（默认）/actual/custom"),
            opt(
                "percent",
                ParamKind::Index,
                "custom 模式下的缩放百分比 10–400",
            ),
        ],
        run: print_ext::print_scale,
    },
    CommandSpec {
        id: "print.split",
        title: "设置拆分为多页打印（列数 × 行数）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("columns", ParamKind::Index, "横向列数 1–20"),
            opt("rows", ParamKind::Index, "纵向行数 1–20"),
        ],
        run: print_ext::print_split,
    },
    CommandSpec {
        id: "print.background",
        title: "开关打印画布背景色",
        effect: Effect::View,
        params: &[ENABLED],
        run: print_ext::print_background,
    },
    CommandSpec {
        id: "print.monochrome",
        title: "开关黑白打印模式",
        effect: Effect::View,
        params: &[ENABLED],
        run: print_ext::print_monochrome,
    },
    CommandSpec {
        id: "print.branch",
        title: "打印指定分支，可选输出可打印 PDF 文件",
        effect: Effect::File,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_branch,
    },
    CommandSpec {
        id: "print.zone",
        title: "打印指定专区，可选输出可打印 PDF 文件",
        effect: Effect::File,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_zone,
    },
    CommandSpec {
        id: "print.gantt",
        title: "打印当前画布甘特图（支持缩放与分页），可选输出 .pdf 文件",
        effect: Effect::File,
        params: &[
            SHEET,
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_gantt,
    },
    CommandSpec {
        id: "print.watermark",
        title: "设置打印与导出水印（大小 small/medium/large、深浅 light/dark）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("size", ParamKind::Text, "small/medium/large"),
            opt("tone", ParamKind::Text, "light/dark"),
            opt("text", ParamKind::Text, "水印文字"),
        ],
        run: print_ext::print_watermark,
    },
    CommandSpec {
        id: "share.collaborate",
        title: "上传完整导图包并开启或加入持久化云端协作会话",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "start（默认）/join/open"),
            opt("cloudId", ParamKind::Text, "协作会话 ID"),
            opt("actor", ParamKind::Text, "当前操作人邮箱"),
            opt("emails", ParamKind::Json, "协作者邮箱字符串数组"),
            opt("role", ParamKind::Text, "editor 或 viewer（默认）"),
            opt("storeDir", ParamKind::Path, "可选共享协作持久化目录"),
            DISCARD,
        ],
        run: share_ext::share_collaborate,
    },
    CommandSpec {
        id: "share.email",
        title: "导出真实导图附件并生成标准 RFC-5322 MIME 邮件草稿（.eml）",
        effect: Effect::View,
        params: &[
            req("to", ParamKind::Text, "收件人邮箱"),
            opt("subject", ParamKind::Text, "邮件主题"),
            opt("body", ParamKind::Text, "邮件正文"),
            opt("format", ParamKind::Text, "xmind（默认）/pdf/png/markdown"),
            opt("attachmentPath", ParamKind::Path, "可选附件输出路径"),
            opt("emlPath", ParamKind::Path, "可选 .eml 邮件草稿输出路径"),
            opt("storeDir", ParamKind::Path, "可选持久化目录"),
        ],
        run: share_ext::share_email,
    },
    CommandSpec {
        id: "share.customizeMenu",
        title: "自定义分享菜单显示或隐藏的分享项",
        effect: Effect::View,
        params: &[
            opt("items", ParamKind::Json, "完整启用的分享项数组"),
            opt("toggle", ParamKind::Text, "切换单个分享项"),
            opt("reset", ParamKind::Bool, "true 恢复默认菜单"),
        ],
        run: share_ext::share_customize_menu,
    },
    CommandSpec {
        id: "share.gallery",
        title: "投稿当前导图至图库、查询状态或撤回投稿",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "submit（默认）/withdraw/status"),
            opt("title", ParamKind::Text, "投稿标题"),
            opt("category", ParamKind::Text, "投稿分类"),
            opt("description", ParamKind::Text, "投稿简介"),
        ],
        run: share_ext::share_gallery,
    },
    CommandSpec {
        id: "share.social",
        title: "分享到社交平台（facebook/x/pinterest/evernote/biggerplate/blog）",
        effect: Effect::View,
        params: &[
            req(
                "platform",
                ParamKind::Text,
                "facebook/x/pinterest/evernote/biggerplate/blog",
            ),
            opt("message", ParamKind::Text, "附言内容"),
        ],
        run: share_ext::share_social,
    },
    CommandSpec {
        id: "share.publicLink",
        title: "生成、吊销或校验访问公开/私密分享链接（含口令哈希、有效期与下载权限控制）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "set（默认）/resolve"),
            opt("visibility", ParamKind::Text, "public（默认）/private/off"),
            opt("allowDownload", ParamKind::Bool, "是否允许下载"),
            opt("password", ParamKind::Text, "访问密码"),
            opt("expiresInDays", ParamKind::Index, "有效天数"),
            opt("token", ParamKind::Text, "action=resolve 时的链接令牌"),
            opt("url", ParamKind::Text, "action=resolve 时的链接地址"),
            opt("cloudId", ParamKind::Text, "协作会话 ID"),
            opt(
                "nowMs",
                ParamKind::Index,
                "可选当前时间戳（毫秒，供过期校验）",
            ),
            opt(
                "downloadPath",
                ParamKind::Path,
                "action=resolve 时下载到的本地路径",
            ),
            OVERWRITE,
            opt("storeDir", ParamKind::Path, "可选共享协作持久化目录"),
        ],
        run: share_ext::share_public_link,
    },
    CommandSpec {
        id: "share.embedLink",
        title: "生成可嵌入网页的 iframe 分享代码",
        effect: Effect::View,
        params: &[
            opt("width", ParamKind::Index, "宽度 200–3840，默认 800"),
            opt("height", ParamKind::Index, "高度 200–2160，默认 600"),
            opt("interactive", ParamKind::Bool, "是否允许交互，默认 true"),
        ],
        run: share_ext::share_embed_link,
    },
    CommandSpec {
        id: "share.publish",
        title: "发布静态网页快照、物理撤回取消发布或校验托管访问",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "publish（默认）/fetch"),
            opt(
                "published",
                ParamKind::Bool,
                "true 发布，false 取消发布，省略切换",
            ),
            opt("allowEdit", ParamKind::Bool, "是否允许网络编辑"),
            opt("allowComment", ParamKind::Bool, "是否允许评论"),
            opt("slug", ParamKind::Text, "自定义访问短名"),
            opt("storeDir", ParamKind::Path, "可选托管存储目录"),
        ],
        run: share_ext::share_publish,
    },
    CommandSpec {
        id: "style.rel.shape",
        title: "设置或清除联系线形状（org.xmind.relationshipShape.*）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt(
                "value",
                ParamKind::Text,
                "形状短名或完整 ID；省略或空串清除",
            ),
        ],
        run: element_style::rel_shape,
    },
    CommandSpec {
        id: "style.rel.line",
        title: "设置联系线的颜色、粗细与线型（空串清除对应项）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: element_style::rel_line,
    },
    CommandSpec {
        id: "style.rel.arrows",
        title: "设置联系线起点与终点箭头样式（org.xmind.arrowShape.*）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt("begin", ParamKind::Text, "起点箭头短名或完整 ID，空串清除"),
            opt("end", ParamKind::Text, "终点箭头短名或完整 ID，空串清除"),
        ],
        run: element_style::rel_arrows,
    },
    CommandSpec {
        id: "style.rel.text",
        title: "设置联系标题的文字样式（字体/字号/字重/斜体/颜色/对齐/修饰）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt("fontFamily", ParamKind::Text, "字体名，空串清除"),
            opt("fontSize", ParamKind::Text, "字号如 14pt，空串清除"),
            opt(
                "fontWeight",
                ParamKind::Text,
                "normal/bold/1-1000，空串清除",
            ),
            opt("fontStyle", ParamKind::Text, "normal/italic，空串清除"),
            opt("color", ParamKind::Text, "#RRGGBB/#RRGGBBAA，空串清除"),
            opt("align", ParamKind::Text, "left/center/right，空串清除"),
            opt(
                "decoration",
                ParamKind::Text,
                "none/underline/line-through，空串清除",
            ),
        ],
        run: element_style::rel_text,
    },
    CommandSpec {
        id: "style.boundary.shape",
        title: "设置或清除外框形状（org.xmind.boundaryShape.*）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt(
                "value",
                ParamKind::Text,
                "形状短名或完整 ID；省略或空串清除",
            ),
        ],
        run: element_style::boundary_shape,
    },
    CommandSpec {
        id: "style.boundary.fill",
        title: "设置外框填充颜色、不透明度与填充方式（空串清除对应项）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("opacity", ParamKind::Text, "不透明度 0–1，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "填充方式如 solid/hachure，空串清除",
            ),
        ],
        run: element_style::boundary_fill,
    },
    CommandSpec {
        id: "style.boundary.border",
        title: "设置外框边框颜色、粗细与线型（空串清除对应项）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: element_style::boundary_border,
    },
    CommandSpec {
        id: "style.boundary.text",
        title: "设置外框标题的文字样式（字体/字号/字重/斜体/颜色/对齐/修饰）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt("fontFamily", ParamKind::Text, "字体名，空串清除"),
            opt("fontSize", ParamKind::Text, "字号如 14pt，空串清除"),
            opt(
                "fontWeight",
                ParamKind::Text,
                "normal/bold/1-1000，空串清除",
            ),
            opt("fontStyle", ParamKind::Text, "normal/italic，空串清除"),
            opt("color", ParamKind::Text, "#RRGGBB/#RRGGBBAA，空串清除"),
            opt("align", ParamKind::Text, "left/center/right，空串清除"),
            opt(
                "decoration",
                ParamKind::Text,
                "none/underline/line-through，空串清除",
            ),
        ],
        run: element_style::boundary_text,
    },
    CommandSpec {
        id: "note.displayAll",
        title: "显示画布上所有笔记",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: notes_ext::notes_display_all,
    },
    CommandSpec {
        id: "doc.stats",
        title: "文档信息",
        effect: Effect::Query,
        params: &[],
        run: doc_stats,
    },
    CommandSpec {
        id: "doc.outline",
        title: "大纲",
        effect: Effect::Query,
        params: &[
            SHEET,
            opt("maxDepth", ParamKind::Index, "只列到第几层，中心主题为 0"),
        ],
        run: doc_outline,
    },
    CommandSpec {
        id: "doc.search",
        title: "查找",
        effect: Effect::Query,
        params: &[
            SEARCH_TEXT,
            MATCH_CASE,
            EXACT,
            NOTES,
            opt("limit", ParamKind::Index, "最多返回多少个主题，默认 100"),
            opt(
                "occurrence",
                ParamKind::Index,
                "改为按出现位置查找，从 0 开始。返回总数 count 和指定的 match，按画布和大纲顺序，先标题后笔记。不能同时给 limit",
            ),
        ],
        run: find_replace::search,
    },
    CommandSpec {
        id: "topic.get",
        title: "主题详情",
        effect: Effect::Query,
        params: &[TOPIC],
        run: topic_get,
    },
    CommandSpec {
        id: "share.invite",
        title: "邀请协作者或由接收方列出/接受/拒绝邀请（send/list/accept/decline）",
        effect: Effect::View,
        params: &[
            req("email", ParamKind::Text, "协作者邮箱"),
            opt(
                "action",
                ParamKind::Text,
                "send（默认）/list/accept/decline",
            ),
            opt("cloudId", ParamKind::Text, "协作会话 ID"),
            opt("role", ParamKind::Text, "角色：editor/viewer，默认 viewer"),
            opt("message", ParamKind::Text, "可选邀请附言"),
            opt("storeDir", ParamKind::Path, "可选共享协作持久化目录"),
        ],
        run: cloud_ext::share_invite,
    },
    CommandSpec {
        id: "share.manageAccess",
        title: "管理访问权限与跨会话鉴权（list/setRole/remove/transferOwner/check）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：list/setRole/remove/transferOwner/check",
            ),
            opt("cloudId", ParamKind::Text, "协作会话 ID"),
            opt("actor", ParamKind::Text, "执行管理动作的操作人邮箱"),
            opt("email", ParamKind::Text, "目标协作者邮箱"),
            opt("role", ParamKind::Text, "新角色：owner/editor/viewer"),
            opt(
                "permission",
                ParamKind::Text,
                "check 时的权限类型：read/write/admin",
            ),
            opt("storeDir", ParamKind::Path, "可选共享协作持久化目录"),
        ],
        run: cloud_ext::share_manage_access,
    },
    CommandSpec {
        id: "share.realtime",
        title: "实时协作开关、跨端 push/pull 同步与冲突检测/合并及光标心跳",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "toggle（默认）/status/push/pull/cursor",
            ),
            opt("cloudId", ParamKind::Text, "协作会话 ID"),
            opt("actor", ParamKind::Text, "当前协作者邮箱"),
            opt("baseRevision", ParamKind::Index, "push 时的本地基线版本号"),
            opt("topic", ParamKind::Text, "cursor 时停留的主题 ID"),
            opt("enabled", ParamKind::Bool, "是否启用实时协作，省略时切换"),
            opt("showCursors", ParamKind::Bool, "是否显示协作者光标"),
            opt("presence", ParamKind::Bool, "是否显示在线状态"),
            opt("storeDir", ParamKind::Path, "可选共享协作持久化目录"),
            DISCARD,
        ],
        run: cloud_ext::share_realtime,
    },
    CommandSpec {
        id: "share.followView",
        title: "跟随或取消跟随协作者视角",
        effect: Effect::View,
        params: &[
            opt("enabled", ParamKind::Bool, "是否开启跟随，默认 true"),
            opt("collaborator", ParamKind::Text, "被跟随协作者邮箱"),
            opt("email", ParamKind::Text, "被跟随协作者邮箱别名"),
        ],
        run: cloud_ext::share_follow_view,
    },
    CommandSpec {
        id: "share.report",
        title: "举报云端内容",
        effect: Effect::View,
        params: &[
            opt(
                "reason",
                ParamKind::Text,
                "原因：spam/copyright/abuse/inappropriate/other",
            ),
            opt("detail", ParamKind::Text, "补充说明"),
            opt("targetId", ParamKind::Text, "被举报资源标识"),
        ],
        run: cloud_ext::share_report,
    },
    CommandSpec {
        id: "cloud.saveToCloud",
        title: "保存当前完整导图包到云端持久化存储或自托管服务（我的导图 / 团队空间）",
        effect: Effect::View,
        params: &[
            opt("space", ParamKind::Text, "空间：myWorks/team，默认 myWorks"),
            opt("folder", ParamKind::Text, "目标文件夹，默认 /"),
            opt("title", ParamKind::Text, "云端文件名"),
            opt("teamId", ParamKind::Text, "团队空间 ID"),
            opt("storeDir", ParamKind::Path, "可选云端持久化仓库目录"),
        ],
        run: cloud_ext::cloud_save_to_cloud,
    },
    CommandSpec {
        id: "cloud.uploadLocal",
        title: "读取完整字节并上传本地文件到团队空间（校验 SHA-256）",
        effect: Effect::View,
        params: &[
            req("teamId", ParamKind::Text, "目标团队 ID"),
            opt("path", ParamKind::Path, "本地文件路径"),
            opt("title", ParamKind::Text, "上传后的文件名"),
            opt("folder", ParamKind::Text, "目标文件夹，默认 /"),
            opt("storeDir", ParamKind::Path, "可选云端持久化仓库目录"),
        ],
        run: cloud_ext::cloud_upload_local,
    },
    CommandSpec {
        id: "cloud.myWorks",
        title: "我的导图（云端文件列表、文件夹、搜索、排序、下载与打开恢复）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：list/search/createFolder/download/open",
            ),
            opt("folder", ParamKind::Text, "筛选或新建文件夹名"),
            opt("query", ParamKind::Text, "搜索关键词"),
            opt("sort", ParamKind::Text, "排序：name/updated/sheets"),
            opt("order", ParamKind::Text, "排序方向：asc/desc"),
            opt("fileId", ParamKind::Text, "download/open 时的云端文件 ID"),
            opt("path", ParamKind::Path, "download 时的本地输出路径"),
            OVERWRITE,
            DISCARD,
            opt("storeDir", ParamKind::Path, "可选云端持久化仓库目录"),
        ],
        run: cloud_ext::cloud_my_works,
    },
    CommandSpec {
        id: "cloud.starred",
        title: "收藏/取消收藏云端导图或列出收藏",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：list/add/remove/toggle"),
            opt("fileId", ParamKind::Text, "云端文件 ID"),
        ],
        run: cloud_ext::cloud_starred,
    },
    CommandSpec {
        id: "cloud.trash",
        title: "云端回收站（list/move/restore/delete/empty，校验实体与垃圾回收）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：list/move/restore/delete/empty",
            ),
            opt("fileId", ParamKind::Text, "云端文件 ID"),
            opt("storeDir", ParamKind::Path, "可选云端持久化仓库目录"),
        ],
        run: cloud_ext::cloud_trash,
    },
    CommandSpec {
        id: "cloud.sharedWithMe",
        title: "与我分享的云端导图（list/add/accept/remove）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：list/add/accept/remove"),
            opt("id", ParamKind::Text, "分享项 ID"),
            opt("title", ParamKind::Text, "导图标题"),
            opt("owner", ParamKind::Text, "所有者邮箱"),
            opt("role", ParamKind::Text, "角色：editor/viewer"),
        ],
        run: cloud_ai_ext::cloud_shared_with_me,
    },
    CommandSpec {
        id: "cloud.team",
        title: "团队与空间管理（list/createTeam/createSpace/inviteMember）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：list/createTeam/createSpace/inviteMember",
            ),
            opt("name", ParamKind::Text, "团队名称"),
            opt("teamId", ParamKind::Text, "团队 ID"),
            opt("space", ParamKind::Text, "空间名称"),
            opt("email", ParamKind::Text, "成员邮箱"),
            opt("role", ParamKind::Text, "成员角色：admin/member/guest"),
        ],
        run: cloud_ai_ext::cloud_team,
    },
    CommandSpec {
        id: "cloud.moveFile",
        title: "移动或重命名云端文件与文件夹",
        effect: Effect::View,
        params: &[
            opt("fileId", ParamKind::Text, "云端文件 ID"),
            opt("title", ParamKind::Text, "新文件名"),
            opt("folder", ParamKind::Text, "目标文件夹"),
            opt("fromFolder", ParamKind::Text, "原文件夹路径"),
            opt("toFolder", ParamKind::Text, "新文件夹路径"),
        ],
        run: cloud_ai_ext::cloud_move_file,
    },
    CommandSpec {
        id: "cloud.multiSheetUpload",
        title: "上传多画布导图（支持超过 3 张画布真实拆包或整包上传并读回校验）",
        effect: Effect::View,
        params: &[
            opt("mode", ParamKind::Text, "上传模式：split（默认）/combined"),
            opt("chunkSize", ParamKind::Index, "每包最大画布数，默认 3"),
            opt("space", ParamKind::Text, "空间：myWorks/team"),
            opt("title", ParamKind::Text, "上传标题"),
            opt("storeDir", ParamKind::Path, "可选云端持久化仓库目录"),
        ],
        run: cloud_ai_ext::cloud_multi_sheet_upload,
    },
    CommandSpec {
        id: "cloud.comments",
        title: "管理主题评论（list/add/edit/delete，支持撤销重做与只读拒绝）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("action", ParamKind::Text, "操作：list/add/edit/delete"),
            opt("commentId", ParamKind::Text, "评论 ID"),
            opt("content", ParamKind::Text, "评论内容"),
            opt("author", ParamKind::Text, "评论作者"),
        ],
        run: cloud_ai_ext::cloud_comments,
    },
    CommandSpec {
        id: "cloud.syncStatus",
        title: "查询云端连接状态、配置后端、离线切换、重连并冲刷待同步队列",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：status/offline/reconnect/sync/configure",
            ),
            opt("storeDir", ParamKind::Path, "持久化云端仓库目录"),
            opt(
                "endpoint",
                ParamKind::Text,
                "自托管 HTTP/HTTPS 同步端点 URL",
            ),
            opt("tokenEnv", ParamKind::Text, "认证令牌环境变量名"),
        ],
        run: cloud_ai_ext::cloud_sync_status,
    },
    CommandSpec {
        id: "ai.agent",
        title: "智能体对话面板：真实模型流式对话与受控命令提案（提案-确认-事务执行，写操作可撤销；未配置 provider 明确报错）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("prompt", ParamKind::Text, "发送给智能体的对话内容"),
            opt(
                "action",
                ParamKind::Text,
                "操作：confirmProposals 确认并执行上一次返回的提案",
            ),
            opt(
                "proposals",
                ParamKind::Json,
                "confirmProposals 时传入的提案数组（[{command,args}]）",
            ),
            opt(
                "autoConfirm",
                ParamKind::Bool,
                "true 时模型提出的写操作立即经命令事务执行（省略则只返回提案不写入）",
            ),
            opt(
                "sessionId",
                ParamKind::Text,
                "指定智能体会话 ID（默认当前会话）",
            ),
            opt("storeDir", ParamKind::Path, "会话持久化仓库目录"),
        ],
        run: cloud_ai_ext::ai_agent,
    },
    CommandSpec {
        id: "ai.agent.discussion",
        title: "切换智能体讨论模式（只对话不修改导图内容）",
        effect: Effect::View,
        params: &[ENABLED],
        run: cloud_ai_ext::ai_agent_discussion,
    },
    CommandSpec {
        id: "ai.agent.idea",
        title: "切换智能体灵感模式与心情选择",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt(
                "mood",
                ParamKind::Text,
                "心情：neutral/creative/analytical/playful/focused",
            ),
        ],
        run: cloud_ai_ext::ai_agent_idea,
    },
    CommandSpec {
        id: "ai.agent.depth",
        title: "切换智能体快速/深度推理模式",
        effect: Effect::View,
        params: &[opt("mode", ParamKind::Text, "模式：fast/deep，省略时切换")],
        run: cloud_ai_ext::ai_agent_depth,
    },
    CommandSpec {
        id: "ai.agent.attachments",
        title: "管理智能体附件（最多 5 个：list/add/remove/clear）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：list/add/remove/clear"),
            opt("name", ParamKind::Text, "附件名称"),
            opt("path", ParamKind::Path, "附件路径"),
            opt("kind", ParamKind::Text, "附件类型"),
            opt("id", ParamKind::Text, "附件 ID"),
        ],
        run: ai_ops_ext::ai_agent_attachments,
    },
    CommandSpec {
        id: "ai.agent.sessions",
        title: "管理智能体会话：按文件隔离真实消息与上下文、持久化跨重启，每文件最多 50 个（list/create/switch/delete/messages）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：list/create/switch/delete/messages",
            ),
            opt("title", ParamKind::Text, "会话标题"),
            opt("id", ParamKind::Text, "会话 ID"),
            opt("storeDir", ParamKind::Path, "会话持久化仓库目录"),
        ],
        run: ai_ops_ext::ai_agent_sessions,
    },
    CommandSpec {
        id: "ai.agent.connectors",
        title: "配置并真实调用智能体连接器（notion 读写/webSearch 搜索/webRead 抓取；未授权或未配置明确报错）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：list/configure/call"),
            opt(
                "connector",
                ParamKind::Text,
                "连接器：notion/webSearch/webRead",
            ),
            ENABLED,
            opt(
                "endpoint",
                ParamKind::Text,
                "连接器服务端点（搜索服务/Notion API 或自托管兼容服务）",
            ),
            opt(
                "tokenEnv",
                ParamKind::Text,
                "令牌环境变量名（绝不存明文令牌）",
            ),
            opt("url", ParamKind::Text, "webRead 抓取的 http(s) 链接"),
            opt("query", ParamKind::Text, "webSearch 搜索词"),
            opt("mode", ParamKind::Text, "notion 模式：read/write"),
            opt("pageId", ParamKind::Text, "notion 页面 ID"),
            opt("title", ParamKind::Text, "notion 写入页面标题"),
            opt("content", ParamKind::Text, "notion 写入正文"),
            opt("parentId", ParamKind::Text, "notion 父页面 ID"),
            opt(
                "maxChars",
                ParamKind::Index,
                "webRead 正文抽取字符上限（200-60000）",
            ),
        ],
        run: ai_ops_ext::ai_agent_connectors,
    },
    CommandSpec {
        id: "ai.agent.review",
        title: "预览、确认或安全撤回智能体改动并提交反馈",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：preview/accept/revert/feedback",
            ),
            opt(
                "txnId",
                ParamKind::Text,
                "可选目标智能体事务 ID（如 ai-txn-2）",
            ),
            opt(
                "expectedState",
                ParamKind::Index,
                "可选期望文档版本号，不一致时拒绝撤回",
            ),
            opt("feedback", ParamKind::Text, "确认附言"),
            opt("rating", ParamKind::Text, "评价：up/down"),
            opt("comment", ParamKind::Text, "反馈说明"),
        ],
        run: ai_ops_ext::ai_agent_review,
    },
    CommandSpec {
        id: "ai.createWithAI",
        title: "一键生成导图：真实读取来源（文本/文件/链接/YouTube 字幕）后调用自选模型生成（未配置/抓取失败明确报错，可撤销）",
        effect: Effect::Edit,
        params: &[
            req("prompt", ParamKind::Text, "生成主题或提纲"),
            opt("source", ParamKind::Text, "来源：text/file/link/youtube"),
            opt("structure", ParamKind::Text, "导图结构 ID"),
            opt("language", ParamKind::Text, "输出语言"),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: ai_ops_ext::ai_create_with_ai,
    },
    CommandSpec {
        id: "ai.workBreakdown",
        title: "AI 工作分解（在主题下生成子任务，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("prompt", ParamKind::Text, "可选分解提示"),
            opt("count", ParamKind::Index, "子任务数量 1–10"),
        ],
        run: ai_ops_ext::ai_work_breakdown,
    },
    CommandSpec {
        id: "ai.growIdeas",
        title: "AI 扩展想法（在主题下生成灵感分支，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("prompt", ParamKind::Text, "可选灵感提示"),
            opt("count", ParamKind::Index, "灵感数量 1–10"),
        ],
        run: ai_ops_ext::ai_grow_ideas,
    },
    CommandSpec {
        id: "ai.todo",
        title: "从真实上下文提取待办任务，预览确认后经命令事务写入（默认只预览不落笔）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("prompt", ParamKind::Text, "可选待办提示"),
            opt("count", ParamKind::Index, "待办数量 1–10"),
            opt(
                "confirm",
                ParamKind::Bool,
                "true 时确认写入（默认 false 只返回候选预览）",
            ),
            opt("autoConfirm", ParamKind::Bool, "同 confirm：确认后立即写入"),
        ],
        run: ai_ops_ext::ai_todo,
    },
    CommandSpec {
        id: "ai.explain",
        title: "为主题生成真实模型解释：默认预览，确认后写入笔记或子主题（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("style", ParamKind::Text, "风格：concise/detailed/eli5"),
            opt("destination", ParamKind::Text, "位置：note/child"),
            opt(
                "confirm",
                ParamKind::Bool,
                "true 时确认写入（默认 false 只预览不写入）",
            ),
            opt("autoConfirm", ParamKind::Bool, "同 confirm：确认后立即写入"),
        ],
        run: ai_ops_ext::ai_explain,
    },
    CommandSpec {
        id: "ai.generateContent",
        title: "使用 AI 为主题生成结构化内容（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("prompt", ParamKind::Text, "生成提示"),
            opt("mode", ParamKind::Text, "模式：children/note"),
            opt("count", ParamKind::Index, "子主题数量 1–10"),
        ],
        run: ai_ops_ext::ai_generate_content,
    },
    CommandSpec {
        id: "ai.provider",
        title: "配置开放 AI 模型提供方（本地 Ollama / 自定义 OpenAI 兼容 API / Anthropic / 本地进程，不绑定官方服务）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "status（默认）/configure/clear"),
            opt(
                "protocol",
                ParamKind::Text,
                "协议：openai-compat/ollama/anthropic/command",
            ),
            opt("endpoint", ParamKind::Text, "HTTP/HTTPS 模型服务地址"),
            opt("model", ParamKind::Text, "文本/对话模型名称"),
            opt("imageEndpoint", ParamKind::Text, "可选图像生成接口地址"),
            opt("imageModel", ParamKind::Text, "可选图像生成模型名称"),
            opt(
                "command",
                ParamKind::Path,
                "protocol=command 时的本地可执行程序路径",
            ),
            opt(
                "args",
                ParamKind::Json,
                "protocol=command 时的参数字符串数组",
            ),
            opt(
                "apiKeyEnv",
                ParamKind::Text,
                "读取密钥的环境变量名（绝不存明文密钥）",
            ),
            opt("timeoutMs", ParamKind::Index, "请求超时毫秒（500–300000）"),
            opt(
                "usageEndpoint",
                ParamKind::Text,
                "自选服务的用量查询端点（ai.credits 如实展示；不配置则报告未知）",
            ),
        ],
        run: crate::ai_provider::command_ai_provider,
    },
    CommandSpec {
        id: "ai.illustration",
        title: "为主题生成配图 / 图片（调用自选图像模型或生成真实 PNG 入包，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "style",
                ParamKind::Text,
                "风格：flat/handDrawn/3d/minimal/watercolor",
            ),
            opt("prompt", ParamKind::Text, "配图描述"),
            opt("width", ParamKind::Index, "宽度 32–2048"),
            opt("height", ParamKind::Index, "高度 32–2048"),
            opt(
                "requireProvider",
                ParamKind::Bool,
                "true 时必须已配置外部图像模型，未配置则明确报错",
            ),
        ],
        run: ai_account_ext::ai_illustration,
    },
    CommandSpec {
        id: "ai.credits",
        title: "AI 用量查看：如实展示自选服务真实用量或明确未知（本软件不绑定计费点数，purchase/consume 一律拒绝）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：status"),
            opt(
                "amount",
                ParamKind::Index,
                "兼容参数（purchase/consume 一律拒绝）",
            ),
        ],
        run: ai_account_ext::ai_credits,
    },
    CommandSpec {
        id: "ai.mapRefine",
        title: "导图精修：语义修改建议默认预览、确认后经命令事务写入（whitespace 为机械规范化路径）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "可选分支主题，默认整张画布"),
            opt("prompt", ParamKind::Text, "可选精修提示"),
            opt(
                "strategy",
                ParamKind::Text,
                "策略：semantic（默认）/whitespace",
            ),
            opt(
                "confirm",
                ParamKind::Bool,
                "true 时确认写入（默认 false 只预览建议）",
            ),
            opt("autoConfirm", ParamKind::Bool, "同 confirm：确认后立即写入"),
            SHEET,
        ],
        run: ai_account_ext::ai_map_refine,
    },
    CommandSpec {
        id: "ai.reorganize",
        title: "重新组织整图或选中主题的子主题顺序与结构：alphabetical/reverse/shortestFirst 或 semantic 模型排序（引用保留，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "可选目标主题，默认中心主题"),
            opt(
                "strategy",
                ParamKind::Text,
                "策略：alphabetical/reverse/shortestFirst",
            ),
            opt("structure", ParamKind::Text, "可选目标结构 ID"),
            SHEET,
        ],
        run: ai_account_ext::ai_reorganize,
    },
    CommandSpec {
        id: "ai.removeImageBackground",
        title: "真实像素级移除主题图片背景并打包为透明 RGBA PNG（拒绝无图或公式渲染图，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("tolerance", ParamKind::Index, "背景色容差 8–120，默认 36"),
        ],
        run: ai_account_ext::ai_remove_image_background,
    },
    CommandSpec {
        id: "ai.thinking",
        title: "思考过程面板：展示真实 AI 活动轨迹（模型/用量/工具记录），复制/加入笔记真实有效，无记录明确报错",
        effect: Effect::Edit,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：toggle/list/copy/addToNote",
            ),
            ENABLED,
            opt("topic", ParamKind::Topic, "addToNote 时的目标主题"),
            opt(
                "content",
                ParamKind::Text,
                "用户提供的思考内容（可选；无内容与无记录时明确报错）",
            ),
        ],
        run: ai_account_ext::ai_thinking,
    },
    CommandSpec {
        id: "ai.mcp",
        title: "配置 Xmind MCP 服务器（开关、传输模式与端口）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("transport", ParamKind::Text, "传输模式：stdio/sse/http"),
            opt("port", ParamKind::Index, "监听端口 1024–65535"),
        ],
        run: ai_account_ext::ai_mcp,
    },
    CommandSpec {
        id: "ai.cli",
        title: "管理 Xmind Skill 与 CLI 工具安装状态",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：status/install/uninstall/skillPackage",
            ),
            opt("binaryPath", ParamKind::Path, "mm 可执行文件来源路径"),
            opt("targetDir", ParamKind::Path, "安装目录或使用包输出目录"),
        ],
        run: ai_account_ext::ai_cli,
    },
    CommandSpec {
        id: "account.signIn",
        title: "账号注册/登录（支持本地加盐哈希凭据库校验与自托管 HTTP 认证）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "login（默认）/register"),
            opt(
                "method",
                ParamKind::Text,
                "方式：email/phone/account/google/apple",
            ),
            opt("identifier", ParamKind::Text, "账号/手机号/邮箱"),
            opt("email", ParamKind::Text, "邮箱地址"),
            opt(
                "password",
                ParamKind::Text,
                "登录或注册密码（绝不明文存储）",
            ),
            opt("name", ParamKind::Text, "显示名称"),
            opt("endpoint", ParamKind::Text, "可选自托管 HTTP 身份认证端点"),
            opt(
                "requireVerified",
                ParamKind::Bool,
                "true 时禁止未验证本地名片",
            ),
            opt("storeDir", ParamKind::Path, "可选本地凭据库目录"),
        ],
        run: ai_account_ext::account_sign_in,
    },
    CommandSpec {
        id: "account.signOut",
        title: "登出当前账号",
        effect: Effect::View,
        params: &[],
        run: ai_account_ext::account_sign_out,
    },
    CommandSpec {
        id: "account.profile",
        title: "查看或更新当前账户资料",
        effect: Effect::View,
        params: &[
            opt("name", ParamKind::Text, "新显示名称"),
            opt("avatar", ParamKind::Text, "头像资源 URI"),
        ],
        run: account_help_ext::account_profile,
    },
    CommandSpec {
        id: "account.giftCard",
        title: "兑换礼品卡",
        effect: Effect::View,
        params: &[req("code", ParamKind::Text, "礼品卡卡密（至少 8 位）")],
        run: account_help_ext::account_gift_card,
    },
    CommandSpec {
        id: "account.coupon",
        title: "应用、查询或清除优惠码",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：apply/list/clear"),
            opt("code", ParamKind::Text, "优惠码"),
        ],
        run: account_help_ext::account_coupon,
    },
    CommandSpec {
        id: "help.news",
        title: "查看产品资讯并支持标记已读",
        effect: Effect::View,
        params: &[opt("markRead", ParamKind::Bool, "是否标记为已读")],
        run: account_help_ext::help_news,
    },
    CommandSpec {
        id: "help.userGuide",
        title: "浏览或检索使用指南章节",
        effect: Effect::View,
        params: &[opt("topic", ParamKind::Text, "筛选关键词")],
        run: account_help_ext::help_user_guide,
    },
    CommandSpec {
        id: "help.feedback",
        title: "生成脱敏诊断草稿包，并支持用户确认后向自托管端点真实送达",
        effect: Effect::View,
        params: &[
            req("message", ParamKind::Text, "反馈正文"),
            opt(
                "category",
                ParamKind::Text,
                "分类：general/bug/feature/performance",
            ),
            opt(
                "includeDiagnostics",
                ParamKind::Bool,
                "是否附带脱敏诊断数据，默认 true",
            ),
            opt("outputPath", ParamKind::Path, "可选诊断草稿 JSON 输出路径"),
            opt("endpoint", ParamKind::Text, "可选自托管 HTTP 反馈接收端点"),
            opt("confirmSend", ParamKind::Bool, "true 确认发送至 endpoint"),
            opt("storeDir", ParamKind::Path, "可选持久化目录"),
        ],
        run: account_help_ext::help_feedback,
    },
    CommandSpec {
        id: "help.whatsNew",
        title: "查看最近更新介绍",
        effect: Effect::View,
        params: &[],
        run: account_help_ext::help_whats_new,
    },
    CommandSpec {
        id: "help.discord",
        title: "获取 Discord 社区入口与频道信息",
        effect: Effect::View,
        params: &[],
        run: account_help_ext::help_discord,
    },
];

// ---- 参数读取 ----

fn text<'a>(args: &'a Args, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

fn flag(args: &Args, name: &str) -> Option<bool> {
    args.get(name).and_then(Value::as_bool)
}

fn index(args: &Args, name: &str) -> Option<usize> {
    args.get(name)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
}

fn topic(session: &Session, args: &Args, name: &str) -> Result<Option<TopicKey>, CommandError> {
    match text(args, name) {
        None => Ok(None),
        Some(id) => session
            .doc()
            .find(id)
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("找不到主题 {id}"))),
    }
}

fn required_topic(session: &Session, args: &Args, name: &str) -> Result<TopicKey, CommandError> {
    topic(session, args, name)?.ok_or_else(|| CommandError::BadArgs(format!("缺少参数 {name}")))
}

fn sheet(session: &Session, args: &Args) -> Result<usize, CommandError> {
    let sheets = session.doc().sheets();
    let found = match args.get("sheet") {
        None => (!sheets.is_empty()).then_some(0),
        Some(Value::String(id)) => sheets.iter().position(|s| &s.id == id),
        Some(other) => other
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n < sheets.len()),
    };
    found.ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))
}

/// 导出时没有画出来的联系线与联系标题条数。图片类导出目前不渲染联系线，
/// 必须在返回里如实报告，不能和没有联系线的画布给出一样的返回。
fn skipped_relationships(session: &Session, sheet: usize) -> (usize, usize) {
    let Some(sheet) = session.doc().sheets().get(sheet) else {
        return (0, 0);
    };
    let Some(rels) = sheet.extra.get("relationships").and_then(Value::as_array) else {
        return (0, 0);
    };
    let titled = rels
        .iter()
        .filter(|r| {
            r.get("title")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty())
                || r.get("attributedTitle").is_some_and(|v| !v.is_null())
        })
        .count();
    (rels.len(), titled)
}

fn position(session: &Session, parent: TopicKey, child: TopicKey) -> Option<usize> {
    session
        .doc()
        .topic(parent)?
        .children()
        .iter()
        .position(|&k| k == child)
}

fn id_of(session: &Session, key: TopicKey) -> String {
    session
        .doc()
        .topic(key)
        .map(|t| t.id.clone())
        .unwrap_or_default()
}

// ---- 文件 ----

fn file_new(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    session.replace_with(Session::blank());
    doc_stats(session, &Args::new())
}

fn file_open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let path = text(args, "path").unwrap_or_default();
    session.replace_with(Session::open(Path::new(path))?);
    session.remember_recent(Path::new(path));
    doc_stats(session, &Args::new())
}

fn safe_file_stem(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c == '/'
                || c == '\\'
                || c == ':'
                || c == '*'
                || c == '?'
                || c == '"'
                || c == '<'
                || c == '>'
                || c == '|'
                || c.is_control()
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        "未命名导图".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn file_save(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let save_loc = session
        .preference("saveLocation")
        .and_then(Value::as_str)
        .unwrap_or("local")
        .to_string();

    if save_loc == "cloud" {
        let mut local_path: Option<String> = None;
        let mut local_written = false;
        if let Some(path) = session.path().map(Path::to_path_buf) {
            local_written = session.save_to(&path, true)?;
            local_path = Some(path.display().to_string());
        }
        let cloud_res = cloud_ext::cloud_save_to_cloud(session, &Args::new())?;
        session.mark_saved_clean();
        let mut out = cloud_res.as_object().cloned().unwrap_or_default();
        out.insert("location".into(), json!("cloud"));
        out.insert("written".into(), json!(true));
        out.insert("localWritten".into(), json!(local_written));
        if let Some(p) = local_path {
            out.insert("path".into(), json!(p));
        }
        return Ok(Value::Object(out));
    }

    if let Some(path) = session.path().map(Path::to_path_buf) {
        let written = session.save_to(&path, true)?;
        return Ok(json!({
            "location": "local",
            "path": path.display().to_string(),
            "written": written,
        }));
    }

    if let Some(dir_str) = session
        .preference("saveDirectory")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let dir = Path::new(dir_str);
        std::fs::create_dir_all(dir)?;
        let raw_title = session
            .doc()
            .sheets()
            .first()
            .and_then(|s| s.title.as_deref())
            .unwrap_or("未命名导图");
        let stem = safe_file_stem(raw_title);
        let mut candidate = dir.join(format!("{stem}.xmind"));
        let mut seq = 2usize;
        while candidate.exists() {
            candidate = dir.join(format!("{stem}-{seq}.xmind"));
            seq += 1;
        }
        let written = session.save_to(&candidate, true)?;
        return Ok(json!({
            "location": "local",
            "path": candidate.display().to_string(),
            "written": written,
        }));
    }

    Err(CommandError::BadArgs(
        "文档还没有保存位置，请用 file.saveAs".into(),
    ))
}

fn file_save_as(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let written = session.save_to(path, flag(args, "overwrite") == Some(true))?;
    Ok(json!({ "path": path.display().to_string(), "written": written }))
}

fn extract_sheet_doc(
    doc: &mm_model::Document,
    sheet_index: usize,
) -> Result<mm_model::Document, CommandError> {
    let src_sheet = doc
        .sheets()
        .get(sheet_index)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let mut out = mm_model::Document::new();
    let mut key_map = std::collections::HashMap::new();
    for old_key in doc.walk(src_sheet.root) {
        let orig = doc
            .topic(old_key)
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        let mut copy = mm_model::Topic::new(orig.id.clone(), orig.title.clone());
        copy.folded = orig.folded;
        copy.structure = orig.structure.clone();
        copy.extra = orig.extra.clone();
        copy.order_locked = orig.order_locked;
        copy.pinned = orig.pinned;
        let new_key = out.alloc(copy)?;
        key_map.insert(old_key, new_key);
        if let Some(old_parent) = orig.parent() {
            let new_parent = *key_map
                .get(&old_parent)
                .ok_or_else(|| CommandError::Internal("画布另存时缺少父主题".into()))?;
            out.link(new_parent, orig.slot().clone(), new_key)?;
        }
    }
    let new_root = *key_map
        .get(&src_sheet.root)
        .ok_or_else(|| CommandError::Internal("画布另存时缺少中心主题".into()))?;
    let mut cloned = src_sheet.clone();
    cloned.root = new_root;
    out.push_sheet(cloned)?;
    Ok(out)
}

fn file_save_sheet_as(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Access::ReadOnly(reason) = session.access() {
        return Err(CommandError::ReadOnly(reason.clone()));
    }
    let path_str = text(args, "path").unwrap_or_default();
    if path_str.is_empty() {
        return Err(CommandError::BadArgs("保存路径不能为空".into()));
    }
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.try_exists()? {
        if !overwrite {
            return Err(CommandError::BadArgs(format!(
                "{} 已存在；确认覆盖请加 overwrite: true",
                path.display()
            )));
        }
        if let Some(source) = session.path()
            && source.canonicalize()? == path.canonicalize()?
        {
            return Err(CommandError::BadArgs(
                "不能用单张画布覆盖当前导图文件".into(),
            ));
        }
    }
    let sheet_index = sheet(session, args)?;
    let single_doc = extract_sheet_doc(session.doc(), sheet_index)?;
    let sheet_id = single_doc.sheets()[0].id.clone();
    let sheet_title = single_doc.sheets()[0].title.clone();
    let topics = single_doc.live_count();
    let bytes = session.package().write(&single_doc)?;
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path.display().to_string(),
        "sheet": sheet_id,
        "sheetIndex": sheet_index,
        "title": sheet_title,
        "topics": topics,
        "bytes": bytes.len(),
    }))
}

fn system_time_ms(t: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    let dur = t.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(dur.as_millis()).ok()
}

fn file_properties(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let (mut topics, mut words, mut characters) = (0usize, 0usize, 0usize);
    for s in doc.sheets() {
        let (t, w, c) = sheet_fields::count_sheet_text(doc, s.root);
        topics += t;
        words += w;
        characters += c;
    }

    let meta_json: Option<Value> = session
        .package()
        .entry_bytes("metadata.json")
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let author = meta_json
        .as_ref()
        .and_then(|m| {
            m.get("author")
                .and_then(Value::as_str)
                .or_else(|| m.pointer("/creator/name").and_then(Value::as_str))
        })
        .map(str::to_string);
    let creator = meta_json.as_ref().and_then(|m| m.get("creator")).cloned();

    let (size_bytes, created, modified) =
        match session.path().and_then(|p| std::fs::metadata(p).ok()) {
            Some(m) => (
                Some(m.len()),
                system_time_ms(m.created()),
                system_time_ms(m.modified()),
            ),
            None => (None, None, None),
        };

    let generation = match session.generation() {
        crate::Generation::Json => "json",
        crate::Generation::LegacyXml => "legacyXml",
        crate::Generation::Unknown => "unknown",
    };
    let access = match session.access() {
        Access::Editable => "editable",
        Access::ReadOnly(_) => "readOnly",
    };

    // 真实统计版本历史总数（持久化仓库 + 内存版本去重）
    let mut version_ids: std::collections::HashSet<String> = session
        .version_history
        .iter()
        .map(|v| v.id.clone())
        .collect();
    if let Some(root) = crate::cloud_store::peek_store_dir(session)
        && let Ok(idx) = crate::cloud_store::load_index(&root)
        && let Some(versions_map) = idx.get("versions").and_then(Value::as_object)
    {
        let doc_key = if let Some(p) = session.path() {
            format!(
                "path-{}",
                &mm_format_xmind::sha256_hex(p.display().to_string().as_bytes())[..16]
            )
        } else if let Some(s) = doc.sheets().first() {
            format!("sheet-{}", s.id)
        } else {
            "default-doc".to_string()
        };
        if let Some(arr) = versions_map.get(&doc_key).and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    version_ids.insert(id.to_string());
                }
            }
        }
    }
    let resource_count = session
        .package()
        .entries()
        .iter()
        .filter(|e| e.name.starts_with("resources/") && !e.name.ends_with('/'))
        .count();
    let encrypted = session.package().is_encrypted() || session.active_encryption().is_some();
    let pending_sync_count = crate::cloud_store::pending_queue_count(session);

    Ok(json!({
        "path": session.path().map(|p| p.display().to_string()),
        "sizeBytes": size_bytes,
        "created": created,
        "modified": modified,
        "author": author,
        "creator": creator,
        "sheets": doc.sheets().len(),
        "topics": topics,
        "words": words,
        "characters": characters,
        "versionCount": version_ids.len(),
        "resourceCount": resource_count,
        "encrypted": encrypted,
        "pendingSyncCount": pending_sync_count,
        "dirty": session.is_dirty(),
        "generation": generation,
        "access": access,
    }))
}

/// 导出文件落盘：未授权覆盖时由 `store::write_new` 原子拒绝已存在目标，消除 check-then-write 竞态。
fn write_export(path: &Path, bytes: &[u8], overwrite: bool) -> Result<(), CommandError> {
    match store::write_file(path, bytes, overwrite) {
        Ok(()) => Ok(()),
        Err(e) if !overwrite && e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(CommandError::BadArgs(format!(
                "{} 已存在；确认覆盖请加 overwrite: true",
                path.display()
            )))
        }
        Err(e) => Err(e.into()),
    }
}

fn file_export_svg(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str = text(args, "path").unwrap_or_default();
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return Err(CommandError::BadArgs(
            "file.export.svg 的路径要以 .svg 结尾".into(),
        ));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    // 内容范围偏好（export.image.content）：currentSheet / allSheets / branch。
    let content = session
        .preference(export_edit_ext::IMAGE_CONTENT_KEY)
        .and_then(Value::as_str)
        .unwrap_or("currentSheet")
        .to_string();
    let sheet_idx = sheet(session, args)?;
    let branch = if content == "branch" {
        topic(session, args, "topic")?.or_else(|| session.branch_root(sheet_idx))
    } else {
        topic(session, args, "topic")?
    };
    let targets: Vec<usize> = if content == "allSheets" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![sheet_idx]
    };
    let mut files = Vec::new();
    for (n, &idx) in targets.iter().enumerate() {
        let (layout, adornments) = match branch {
            Some(k) if idx == sheet_idx => {
                export_helpers::branch_layout_adornments(session, idx, k)?
            }
            _ => export_helpers::layout_with_adornments(session, idx)?,
        };
        let overlays = export_helpers::export_overlays(session, idx, false);
        let image = {
            let package = session.package();
            mm_export::svg_full(
                session.doc(),
                &layout,
                &|entry| package.entry_bytes(entry).ok().flatten(),
                Some(&adornments),
                &overlays,
            )
        };
        let target = if targets.len() > 1 {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sheet");
            path.with_file_name(format!("{stem}-{}.svg", n + 1))
        } else {
            path.to_path_buf()
        };
        write_export(&target, image.as_bytes(), overwrite)?;
        files.push(json!({
            "path": target.display().to_string(),
            "sheetIndex": idx,
            "width": layout.bounds.w,
            "height": layout.bounds.h,
            "topics": layout.nodes.len(),
            "renderedRelationships": adornments.rendered_relationships,
            "renderedRelationshipTitles": adornments.rendered_relationship_titles,
            "skippedRelationships": adornments.skipped_relationships,
            "skippedRelationshipTitles": adornments.skipped_relationship_titles,
            "skippedSummaries": adornments.skipped_summaries,
            "skippedCallouts": adornments.skipped_callouts,
            "skippedBoundaries": adornments.skipped_boundaries,
        }));
    }
    let single = targets.len() == 1;
    let first = files.first().cloned().unwrap_or_else(|| json!({}));
    Ok(json!({
        "path": if single { json!(path_str) } else { Value::Null },
        "files": files,
        "content": content,
        "branch": branch.map(|k| id_of(session, k)),
        "topics": first.get("topics").cloned().unwrap_or(json!(0)),
        "width": first.get("width").cloned().unwrap_or(json!(0)),
        "height": first.get("height").cloned().unwrap_or(json!(0)),
        // 以下两项不为空时，画面和原版会有出入。
        "unsupportedStructure": export_helpers::layout_with_adornments(session, sheet_idx).ok().and_then(|(l, _)| l.unsupported_structure),
        "skippedTopics": first.get("skippedTopics").cloned().unwrap_or(json!(0)),
        "renderedRelationships": first.get("renderedRelationships").cloned().unwrap_or(json!(0)),
        "renderedRelationshipTitles": first.get("renderedRelationshipTitles").cloned().unwrap_or(json!(0)),
        // 端点缺失或指向不认识的对象的关系线如实报告。
        "skippedRelationships": first.get("skippedRelationships").cloned().unwrap_or(json!(0)),
        "skippedRelationshipTitles": first.get("skippedRelationshipTitles").cloned().unwrap_or(json!(0)),
        "skippedSummaries": first.get("skippedSummaries").cloned().unwrap_or(json!(0)),
        "skippedCallouts": first.get("skippedCallouts").cloned().unwrap_or(json!(0)),
        "skippedBoundaries": first.get("skippedBoundaries").cloned().unwrap_or(json!(0)),
        "watermarkNote": export_helpers::watermark_image_unsupported(session, sheet_idx),
    }))
}

// ---- 撤销重做 ----

fn edit_undo(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({ "undone": session.undo()? }))
}

fn edit_redo(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({ "redone": session.redo()? }))
}

// ---- 主题 ----

/// 新主题的标题。没给标题时按原版的做法起一个默认标题（docs/observed/01 第二节，
/// 中文界面）：挂在中心主题下叫「分支主题 N」，其余叫「细分主题 N」。
///
/// N 取「父主题现有的子主题数 + 1」。原版记录只有两个点：已有 4 个分支时得到 5，
/// 没有子主题时得到 1；中间删过主题、或标题已被占用时原版怎么编号，未经原版确认。
/// 原版还会给这样的主题写 `titleUnedited`，这个字段还没有建模，这里不写。
fn title_or_default(session: &Session, parent: TopicKey, given: Option<&str>) -> String {
    if let Some(title) = given {
        return title.to_string();
    }
    let node = session.doc().topic(parent);
    let number = node.map_or(0, |t| t.children().len()) + 1;
    if node.is_some_and(|t| t.parent().is_none()) {
        format!("分支主题 {number}")
    } else {
        format!("细分主题 {number}")
    }
}

fn topic_add_child(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent = required_topic(session, args, "parent")?;
    let node = session.doc().topic(parent);
    let len = node.map_or(0, |t| t.children().len());
    let folded = node.is_some_and(|t| t.folded);
    let title = title_or_default(session, parent, text(args, "title"));
    let (key, id) = session.new_topic(title)?;
    session.apply(Op::Attach {
        topic: key,
        parent,
        index: index(args, "index").unwrap_or(len),
    })?;
    if folded {
        // 往折叠的主题里加子主题时展开它，否则新主题看不见。
        session.apply(Op::SetFolded {
            topic: parent,
            folded: false,
        })?;
    }
    Ok(json!({ "id": id }))
}

fn topic_add_sibling(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let anchor = required_topic(session, args, "topic")?;
    let node = session
        .doc()
        .topic(anchor)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let parent = node.parent().ok_or_else(|| {
        CommandError::BadArgs("中心主题没有同级主题，请改用 topic.addChild".into())
    })?;
    if node.slot() != &Slot::Attached {
        return Err(mm_model::ModelError::NotAttached.into());
    }
    let at = position(session, parent, anchor)
        .ok_or_else(|| CommandError::Internal("主题不在父主题的子项里".into()))?;
    let title = title_or_default(session, parent, text(args, "title"));
    let (key, id) = session.new_topic(title)?;
    session.apply(Op::Attach {
        topic: key,
        parent,
        index: at + usize::from(flag(args, "before") != Some(true)),
    })?;
    Ok(json!({ "id": id }))
}

fn resize_summary(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let topic = required_topic(s, args, "topic")?;
    let start = index(args, "start").ok_or_else(|| CommandError::BadArgs("start".into()))?;
    let end = index(args, "end").ok_or_else(|| CommandError::BadArgs("end".into()))?;
    let (_, _, old_s, old_e) = s.doc().summary_range(topic)?;
    let changed = old_s != start || old_e != end;
    if changed {
        s.apply(Op::SetSummaryRange { topic, start, end })?;
    }
    Ok(json!({"changed": changed}))
}
/// 重设联系的控制点：移除 controlPoints 字段
fn reset_relationship_points(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(s, args)?;
    let id =
        text(args, "relationship").ok_or_else(|| CommandError::BadArgs("缺少联系 ID".into()))?;

    // 读取联系对象，确认存在
    let obj = relationship(s, sheet, id)?;

    // 仅当 controlPoints 存在时才执行删除
    let changed = obj.get("controlPoints").is_some();
    if changed {
        s.apply(Op::SetRelationshipPoints {
            sheet,
            id: id.into(),
            value: None,
            position: None,
        })?;
    }

    Ok(json!({ "changed": changed }))
}
fn relationship<'a>(s: &'a Session, sheet: usize, id: &str) -> Result<&'a Value, CommandError> {
    if id.is_empty() {
        return Err(CommandError::BadArgs("联系 ID 不能为空".into()));
    }
    let arr = s.doc().sheets()[sheet]
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("画布没有联系".into()))?;
    let mut matches = arr
        .iter()
        .filter(|v| v.get("id").and_then(Value::as_str) == Some(id));
    let obj = matches
        .next()
        .ok_or_else(|| CommandError::BadArgs(format!("找不到联系 {}", id)))?;
    if matches.next().is_some() {
        return Err(CommandError::BadArgs("联系 ID 重复".into()));
    }
    Ok(obj)
}
fn edit_relationship_title(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(s, args)?;
    let id =
        text(args, "relationship").ok_or_else(|| CommandError::BadArgs("relationship".into()))?;
    let title = text(args, "title").ok_or_else(|| CommandError::BadArgs("title".into()))?;
    let obj = relationship(s, sheet, id)?;
    if obj.get("attributedTitle").is_some() {
        return Err(CommandError::BadArgs("联系含富文本，不能覆盖".into()));
    }
    let has_title = obj.get("title").and_then(Value::as_str) == Some(title);
    let no_placeholder = obj.get("titleUnedited").is_none();
    if has_title && no_placeholder {
        return Ok(json!({"changed": false}));
    }
    s.apply(Op::SetRelationshipText {
        sheet,
        id: id.to_string(),
        placeholder: false,
        value: Some(json!(title)),
        position: None,
    })?;
    if !no_placeholder {
        s.apply(Op::SetRelationshipText {
            sheet,
            id: id.to_string(),
            placeholder: true,
            value: None,
            position: None,
        })?;
    }
    Ok(json!({"changed": true}))
}
fn topic_set_title(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    session.apply(Op::SetTitle {
        topic: key,
        title: text(args, "title").map(str::to_string),
    })?;
    topic_edit::clear_callout_placeholder(session, key)?;
    Ok(Value::Null)
}

fn topic_delete(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let removed = session.doc().walk(key).count();
    session.apply(Op::Detach { topic: key })?;
    Ok(json!({ "removed": removed }))
}

fn topic_move(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    // 普通主题拖出画布变自由主题（topic.dragMove 缺口）：floating 需要 x/y 落点坐标，
    // 不能与 parent/before/after/index/dx/dy 混用。整棵子树随迁，一步撤销还原。
    if flag(args, "floating") == Some(true) {
        let has_exclusive = ["parent", "before", "after", "index", "dx", "dy"]
            .iter()
            .any(|k| args.contains_key(*k));
        if has_exclusive {
            return Err(CommandError::BadArgs(
                "拖出为自由主题不能与 parent/before/after/index/dx/dy 混用".into(),
            ));
        }
        let coord = |name: &str| -> Result<f64, CommandError> {
            let v = args
                .get(name)
                .and_then(Value::as_f64)
                .ok_or_else(|| CommandError::BadArgs(format!("拖出为自由主题需要 {name} 坐标")))?;
            if !v.is_finite() || v.abs() > 1e7 {
                return Err(CommandError::BadArgs(format!(
                    "{name} 须为有限数且绝对值不超过一千万"
                )));
            }
            Ok(v)
        };
        let x = coord("x")?;
        let y = coord("y")?;
        let key = required_topic(session, args, "topic")?;
        let node = session
            .doc()
            .topic(key)
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        if node.parent().is_none() {
            return Err(CommandError::BadArgs("中心主题不能拖出为自由主题".into()));
        }
        if node.slot() != &mm_model::Slot::Attached {
            return Err(CommandError::BadArgs(
                "只有普通子主题能拖出为自由主题；已有自由主题请用 dx/dy 位移".into(),
            ));
        }
        let page = session
            .doc()
            .sheet_of(key)
            .ok_or(mm_model::ModelError::NoSuchSheet)?;
        let root = session.doc().sheets()[page].root;
        let root_topic = session
            .doc()
            .topic(root)
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        if root_topic.order_locked {
            return Err(mm_model::ModelError::OrderLocked(root_topic.id.clone()).into());
        }
        let aux = root_topic.aux();
        let (group, index) = match aux.iter().position(|g| g.kind == "detached") {
            Some(gi) => (gi, aux[gi].items.len()),
            None => (aux.len(), 0),
        };
        // 先落位坐标，再摘下原位置，最后挂到画布根的 detached 组。
        session.apply(Op::SetTopicField {
            topic: key,
            key: "position".into(),
            value: Some(json!({ "x": x, "y": y })),
            position: None,
        })?;
        session.apply(Op::Detach { topic: key })?;
        session.apply(Op::AttachFloating {
            topic: key,
            parent: root,
            group,
            index,
        })?;
        return Ok(json!({ "floating": true, "position": { "x": x, "y": y } }));
    }
    if args.contains_key("floating") {
        return Err(CommandError::BadArgs("floating 只接受 true".into()));
    }
    if args.contains_key("dx") || args.contains_key("dy") {
        let has_dx = args.contains_key("dx");
        let has_dy = args.contains_key("dy");
        let has_exclusive = ["parent", "before", "after", "index"]
            .iter()
            .any(|k| args.contains_key(*k));
        if !(has_dx && has_dy) || has_exclusive {
            return Err(CommandError::BadArgs(
                "移动自由主题 需要同时提供 dx 和 dy，且不能含 parent/before/after/index".into(),
            ));
        }
        return topic_edit::move_floating(session, args);
    }

    let key = required_topic(session, args, "topic")?;
    let parent = required_topic(session, args, "parent")?;
    let before = topic(session, args, "before")?;
    let after = topic(session, args, "after")?;
    let explicit = index(args, "index");
    if usize::from(before.is_some())
        + usize::from(after.is_some())
        + usize::from(explicit.is_some())
        > 1
    {
        return Err(CommandError::BadArgs(
            "before、after、index 只能填一个".into(),
        ));
    }

    // 位置按「先把主题取走，再放回去」计算，所以同一个父主题下要扣掉它自己。
    let current = position(session, parent, key);
    let target = match before.or(after) {
        Some(sibling) if sibling == key => {
            return Err(CommandError::BadArgs("不能相对主题自己定位".into()));
        }
        Some(sibling) => {
            let at = position(session, parent, sibling).ok_or_else(|| {
                CommandError::BadArgs("before / after 指定的主题不是新父主题的子主题".into())
            })?;
            let at = at - usize::from(current.is_some_and(|c| c < at));
            at + usize::from(after.is_some())
        }
        None => match explicit {
            Some(at) => at,
            None => {
                let len = session
                    .doc()
                    .topic(parent)
                    .map_or(0, |t| t.children().len());
                len - usize::from(current.is_some())
            }
        },
    };
    session.apply(Op::Move {
        topic: key,
        parent,
        index: target,
    })?;
    Ok(json!({ "index": target }))
}

fn topic_set_folded(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let current = session.doc().topic(key).is_some_and(|t| t.folded);
    let folded = flag(args, "folded").unwrap_or(!current);
    if folded != current {
        session.apply(Op::SetFolded { topic: key, folded })?;
    }
    Ok(json!({ "folded": folded }))
}

// ---- 画布 ----

fn go_to_central(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let target = &session.doc().sheets()[index];
    Ok(json!({"sheetIndex": index, "sheet": target.id, "rootTopic": id_of(session, target.root)}))
}

fn sheet_add(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let count = session.doc().sheets().len();
    let title = match text(args, "title") {
        Some(title) => title.to_string(),
        None => format!("画布 {}", count + 1),
    };
    let sheet = session.new_sheet(title)?;
    let (id, root) = (sheet.id.clone(), id_of(session, sheet.root));
    session.apply(Op::InsertSheet {
        index: count,
        sheet: Box::new(sheet),
    })?;
    Ok(json!({ "id": id, "rootTopic": root }))
}

fn sheet_prev(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let current = sheet(session, args)?;
    let target = current.saturating_sub(1);
    Ok(
        json!({"sheet": session.doc().sheets()[target].id, "sheetIndex": target, "moved": target != current}),
    )
}

fn sheet_next(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let current = sheet(session, args)?;
    let target = (current + 1).min(session.doc().sheets().len() - 1);
    Ok(
        json!({"sheet": session.doc().sheets()[target].id, "sheetIndex": target, "moved": target != current}),
    )
}

fn sheet_rename(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(session, args)?;
    session.apply(Op::SetSheetTitle {
        sheet,
        title: text(args, "title").map(str::to_string),
    })?;
    Ok(Value::Null)
}

fn sheet_remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    session.apply(Op::RemoveSheet { index })?;
    Ok(Value::Null)
}

// ---- 查询 ----

fn doc_stats(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let sheets: Vec<Value> = doc
        .sheets()
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "title": s.title,
                "rootTopic": id_of(session, s.root),
                "topics": doc.walk(s.root).count(),
            })
        })
        .collect();
    let (access, reason) = match session.access() {
        Access::Editable => ("editable", None),
        Access::ReadOnly(reason) => ("readOnly", Some(reason.as_str())),
    };
    Ok(json!({
        "path": session.path().map(|p| p.display().to_string()),
        "access": access,
        "readOnlyReason": reason,
        "readable": session.is_readable(),
        "active":session.tab_index(), "tabs":tab_info(session)["tabs"].take(),
        "zoom": session.zoom,
        "navigation": session.view.navigation,
        "outliner":session.view.outliner,
        "overview":session.view.overview,
        "smartGuideline":session.view.smart_guideline,
        "alwaysGuideline":session.always_guideline(),
        "guidelineVisible":session.show_guideline(),
        "appearance":session.appearance(),
    "floatingToolbar":session.floating_toolbar_mode(),
        "defaultZoom":session.default_zoom(),
        "addTopicButton":session.add_topic_button(),
        "formatPanel": session.view.format_panel,
        "visibleTags": (session.view.navigation==Some("markers")).then(||session.tag_rows().len()),
        "visibleNotes": (session.view.navigation==Some("notes")).then(||session.note_rows().len()),
        "dirty": session.is_dirty(),
        "canUndo": session.can_undo(),
        "canRedo": session.can_redo(),
        "topics": doc.live_count(),
        "sheets": sheets,
        "notices": session.diagnostics().iter().map(|d| json!({
            "code": d.code,
            "message": d.message,
        })).collect::<Vec<_>>(),
    }))
}

fn doc_outline(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let root = doc.sheets()[sheet(session, args)?].root;
    let max_depth = index(args, "maxDepth").unwrap_or(usize::MAX);
    let mut rows = Vec::new();
    let mut stack = vec![(root, 0usize, None::<&str>)];
    while let Some((key, depth, kind)) = stack.pop() {
        let Some(node) = doc.topic(key) else { continue };
        let mut row = json!({
            "id": node.id,
            "title": node.title,
            "depth": depth,
            "children": node.children().len(),
        });
        if let Some(fields) = row.as_object_mut() {
            if node.folded {
                fields.insert("folded".into(), Value::Bool(true));
            }
            if let Some(kind) = kind {
                fields.insert("kind".into(), Value::String(kind.into()));
            }
        }
        rows.push(row);
        if depth < max_depth {
            for group in node.aux().iter().rev() {
                for &child in group.items.iter().rev() {
                    stack.push((child, depth + 1, Some(group.kind.as_str())));
                }
            }
            for &child in node.children().iter().rev() {
                stack.push((child, depth + 1, None));
            }
        }
    }
    Ok(Value::Array(rows))
}

fn topic_get(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let doc = session.doc();
    let node = doc.topic(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
    let ids =
        |keys: &[TopicKey]| -> Vec<String> { keys.iter().map(|&k| id_of(session, k)).collect() };
    Ok(json!({
        "id": node.id,
        "title": node.title,
        "parent": node.parent().map(|p| id_of(session, p)),
        "kind": match node.slot() {
            Slot::Attached => "attached",
            Slot::Aux(kind) => kind.as_str(),
        },
        "children": ids(node.children()),
        "other": node.aux().iter().map(|g| json!({
            "kind": g.kind,
            "topics": ids(&g.items),
        })).collect::<Vec<_>>(),
        "sheet": doc.sheet_of(key).and_then(|i| doc.sheets().get(i)).map(|s| s.id.clone()),
        "folded": node.folded,
        "structure": node.structure,
        // 本软件还不认识、但会原样保留的字段。
        "preservedFields": node.extra.keys().collect::<Vec<_>>(),
        "childOrderLocked": node.order_locked,
        "referenced": node.pinned,
    }))
}

fn fit_map(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let idx = sheet(s, args)?;
    let viewport = |name: &str| {
        args.get(name)
            .and_then(Value::as_u64)
            .filter(|&v| v > 80)
            .map(|v| (v - 80) as f64)
            .ok_or_else(|| {
                CommandError::BadArgs(format!("视口 {name} 必须大于 80，四周各留 40 像素"))
            })
    };
    let (avail_w, avail_h) = (viewport("width")?, viewport("height")?);
    let cw = args.get("contentWidth").and_then(Value::as_u64);
    let ch = args.get("contentHeight").and_then(Value::as_u64);
    let (cw, ch) = match (cw, ch) {
        (Some(cw), Some(ch)) if cw > 0 && ch > 0 => (cw as f64, ch as f64),
        (None, None) => {
            let layout = mm_layout::layout_branch(
                s.doc(),
                idx,
                s.branch_root(idx),
                &EstimateMeasurer,
                &Metrics::default(),
            )
            .ok_or_else(|| CommandError::BadArgs("无法获取画布布局".into()))?;
            (f64::from(layout.bounds.w), f64::from(layout.bounds.h))
        }
        _ => {
            return Err(CommandError::BadArgs(
                "contentWidth 与 contentHeight 必须成对提供且为正整数".into(),
            ));
        }
    };
    if !(cw > 0.0 && ch > 0.0 && cw.is_finite() && ch.is_finite()) {
        return Err(CommandError::BadArgs("导图没有有效的内容尺寸".into()));
    }
    let scale = (avail_w / cw).min(avail_h / ch);
    Ok(set_zoom(s, scale))
}

fn set_zoom(s: &mut Session, zoom: f64) -> Value {
    s.zoom = zoom.clamp(0.1, 4.0);
    json!({"zoom":s.zoom})
}

fn navigation(s: &mut Session, args: &Args, panel: &'static str) -> Value {
    toggle_panel(&mut s.view.navigation, args, panel);
    json!({"enabled":s.view.navigation==Some(panel),"navigation":s.view.navigation})
}

fn format_panel(s: &mut Session, args: &Args, panel: &'static str) -> Value {
    toggle_panel(&mut s.view.format_panel, args, panel);
    json!({"enabled":s.view.format_panel==Some(panel),"formatPanel":s.view.format_panel})
}

fn toggle_panel(current: &mut Option<&'static str>, args: &Args, panel: &'static str) {
    let active = *current == Some(panel);
    let enabled = flag(args, "enabled").unwrap_or(!active);
    if enabled {
        *current = Some(panel);
    } else if active {
        *current = None;
    }
}

fn outline_create(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    if s.doc().sheets().iter().any(|sheet| sheet.root == key) {
        let mut child = args.clone();
        child.insert("parent".into(), json!(id_of(s, key)));
        return topic_add_child(s, &child);
    }
    topic_add_sibling(s, args)
}

fn outline_delete(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let parent = s
        .doc()
        .topic(key)
        .and_then(|t| t.parent())
        .ok_or_else(|| CommandError::BadArgs("不能删除大纲根主题".into()))?;
    let at = position(s, parent, key).ok_or(mm_model::ModelError::NotAttached)?;
    let siblings = s
        .doc()
        .topic(parent)
        .ok_or(mm_model::ModelError::NoSuchTopic)?
        .children();
    let next = siblings
        .get(at + 1)
        .or_else(|| at.checked_sub(1).and_then(|i| siblings.get(i)))
        .copied()
        .unwrap_or(parent);
    let next = id_of(s, next);
    let mut result = topic_delete(s, args)?;
    result["next"] = json!(next);
    Ok(result)
}

fn outline_next_sibling(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let doc = s.doc();
    let target = doc
        .topic(key)
        .and_then(|t| t.parent())
        .and_then(|parent| {
            let index = position(s, parent, key)?;
            doc.topic(parent)?.children().get(index + 1)
        })
        .ok_or_else(|| CommandError::BadArgs("没有下一个同级主题".into()))?;
    Ok(json!({"topic":id_of(s,*target),"sheetIndex":doc.sheet_of(*target)}))
}

fn caret_target(s: &Session, args: &Args, end: bool) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let topic = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let value = text(args, "draft").unwrap_or_else(|| topic.title_str());
    let offset = if end { value.chars().count() } else { 0 };
    Ok(json!({"topic":topic.id,"offset":offset,"sheetIndex":s.doc().sheet_of(key)}))
}

fn line_break(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let topic = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let draft = text(args, "draft");
    let value = draft.unwrap_or_else(|| topic.title_str());
    let len = value.chars().count();
    let start = index(args, "start").unwrap_or(len);
    let end = index(args, "end").unwrap_or(start);
    if start > end || end > len {
        return Err(CommandError::BadArgs("换行选区超出标题范围".into()));
    }
    let mut title: String = value.chars().take(start).collect();
    title.push('\n');
    title.extend(value.chars().skip(end));
    if draft.is_none() {
        s.apply(Op::SetTitle {
            topic: key,
            title: Some(title.clone()),
        })?;
        topic_edit::clear_callout_placeholder(s, key)?;
    }
    Ok(json!({"title":title,"offset":start+1}))
}

fn tab_info(s: &Session) -> Value {
    json!({
        "active": s.tab_index(),
        "tabs": s.tabs().map(|t| json!({
            "untitled": t.path().is_none(),
            "dirty": t.is_dirty(),
        })).collect::<Vec<_>>(),
    })
}

/// 复用窗口已量字的布局。参数校验和选点与无窗口命令共用。
pub fn navigate_with_layout(
    s: &Session,
    id: &str,
    args: &Args,
    layout: &mm_layout::SheetLayout,
) -> Result<Value, CommandError> {
    find(id)
        .ok_or_else(|| CommandError::UnknownCommand(id.into()))?
        .check_args(args)?;
    match id {
        "select.navigate" => selection::navigate_in(s, args, Some(layout)),
        "select.extend" => selection::extend_in(s, args, Some(layout)),
        "select.boxSelect" => selection::box_select_in(s, args, Some(layout)),
        _ => Err(CommandError::BadArgs("只支持画布方向键和框选命令".into())),
    }
}

fn floating_toolbar(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let action = text(args, "action").unwrap_or_default();
    let mut content = "";

    match action {
        "style" => {
            s.view.format_panel = Some("style");
        }
        "marker" => {
            s.view.format_panel = Some("marker");
        }
        "note" => {
            if let Some(notes) = s.doc().topic(key).and_then(|t| t.extra.get("notes")) {
                if elements::RICH_NOTES.iter().any(|k| notes.get(*k).is_some()) {
                    return Err(CommandError::BadArgs("已有富文本笔记，跳过纯文本".into()));
                }
                content = notes
                    .pointer("/plain/content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CommandError::BadArgs("笔记格式未知，无法编辑".into()))?;
            }
        }
        _ => {
            return Err(CommandError::BadArgs(format!(
                "未知的浮动工具栏动作 {action}"
            )));
        }
    }

    Ok(json!({
        "topic": id_of(s, key),
        "sheetIndex": s.doc().sheet_of(key),
        "action": action,
        "text": content,
    }))
}

pub fn zen_keys() -> Vec<(&'static str, &'static str)> {
    let [save, undo, redo, exit] = if cfg!(target_os = "macos") {
        ["⌘S", "⌘Z", "⇧⌘Z", "⌥⌘F"]
    } else {
        ["Ctrl+S", "Ctrl+Z", "Ctrl+Shift+Z", "Ctrl+Alt+F"]
    };
    vec![
        ("添加子主题", "Tab"),
        ("添加同级主题", "Enter"),
        ("编辑标题", "Space"),
        ("保存", save),
        ("撤销", undo),
        ("重做", redo),
        ("切换专注模式", exit),
    ]
}

fn zen_popup(s: &mut Session, args: &Args, name: &'static str) -> Result<Value, CommandError> {
    if s.view.zen.is_none() {
        return Err(CommandError::BadArgs("请先进入专注模式".into()));
    }
    let enabled = flag(args, "enabled").unwrap_or(s.view.zen_popup != Some(name));
    if enabled {
        s.view.zen_popup = Some(name);
    } else if s.view.zen_popup == Some(name) {
        s.view.zen_popup = None;
    }
    Ok(json!({ "enabled": enabled }))
}

pub fn pitch_keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("空格 / → / ↓", "下一步"),
        ("← / ↑", "上一步"),
        ("Shift + →", "跳过分支"),
        ("Shift + ←", "返回上级"),
        ("A", "切换动效"),
        ("Esc / Q", "退出演说"),
        ("?", "快捷键"),
    ]
}
