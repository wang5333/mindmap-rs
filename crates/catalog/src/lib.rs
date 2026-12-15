//! 功能清单。
//!
//! 每一项是对标软件的一个功能：它在本软件里叫什么命令、属于哪个验收编号、
//! 计划在哪个阶段完成。`cargo xtask parity` 拿这份清单对照命令注册表和测试，
//! 生成 `docs/parity-checklist.md`。进度只能由代码和测试改变，不能手填。
//!
//! 清单目前是按 `docs/acceptance.md` 的 94 组验收任务拆出来的，**还没有对照
//! 原版的菜单、右键菜单和快捷键逐项盘点**。盘点后发现的漏项直接加到这里。

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    R1,
    R2,
    R3,
    R4,
    R5,
}

impl Stage {
    pub const ALL: [Stage; 5] = [Stage::R1, Stage::R2, Stage::R3, Stage::R4, Stage::R5];

    pub fn name(self) -> &'static str {
        match self {
            Stage::R1 => "R1",
            Stage::R2 => "R2",
            Stage::R3 => "R3",
            Stage::R4 => "R4",
            Stage::R5 => "R5",
        }
    }
}

/// 这个功能靠什么实现，决定了它怎样算「已接通」。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// 引擎命令，没有窗口也能执行。命令注册表里有同名命令才算接通。
    Command,
    /// 一种布局结构。布局层实现了同名结构才算接通。
    Layout,
    /// 只存在于桌面窗口里的交互（缩放、拖动、输入法、面板）。
    Window,
    /// 依赖操作系统的能力（打印、文件关联、录音）。
    System,
    /// 需要联网服务（同步、协作、分享）。
    Service,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub group: &'static str,
    /// 命令 ID；布局项是 `structure.<结构名>`。
    pub id: &'static str,
    pub title: &'static str,
    /// `docs/acceptance.md` 里的验收编号。
    pub accept: &'static [&'static str],
    pub stage: Stage,
    pub reach: Reach,
}

pub fn items() -> &'static [Item] {
    ITEMS
}

const fn item(
    group: &'static str,
    id: &'static str,
    title: &'static str,
    accept: &'static [&'static str],
    stage: Stage,
    reach: Reach,
) -> Item {
    Item {
        group,
        id,
        title,
        accept,
        stage,
        reach,
    }
}

use Reach::{Command, Layout, Service, System, Window};
use Stage::{R1, R2, R3, R4, R5};

const FILE: &str = "文件";
const EDIT: &str = "编辑";
const TOPIC: &str = "主题";
const INSERT: &str = "插入";
const STRUCTURE: &str = "结构";
const STYLE: &str = "样式";
const VIEW: &str = "视图";
const SHEET: &str = "画布";
const EXCHANGE: &str = "导入导出";
const PROJECT: &str = "项目与演讲";
const TEAM: &str = "协作";
const AI: &str = "AI 与自动化";

#[rustfmt::skip]
static ITEMS: &[Item] = &[
    // ---- 文件 ----
    item(FILE, "file.new", "新建", &["F07"], R1, Command),
    item(FILE, "file.open", "打开（未知内容只读保护）", &["F01", "F05", "F13"], R1, Command),
    item(FILE, "file.save", "保存（外部改动检查）", &["F07", "F09"], R1, Command),
    item(FILE, "file.saveAs", "另存为", &["F07"], R1, Command),
    item(FILE, "file.recover", "崩溃后恢复未保存的修改", &["F08"], R1, Command),
    item(FILE, "file.openRecent", "最近打开", &["F11"], R2, Window),
    item(FILE, "file.associate", "文件关联与拖入打开", &["F11"], R2, System),
    item(FILE, "file.reload", "外部改动后比较或重新载入", &["F09"], R2, Command),
    item(FILE, "file.open.earlyJson", "早期 JSON 文件", &["F03"], R2, Command),
    item(FILE, "file.open.zones", "26.02 之后带区域的新结构文件", &["F02"], R3, Command),
    item(FILE, "file.migrate.legacyXml", "迁移 XMind 8 及旧 XML 文件", &["F04"], R3, Command),
    item(FILE, "file.merge", "合并文档", &["F10"], R3, Command),
    item(FILE, "file.split", "另存单张画布或分支", &["F10"], R3, Command),
    item(FILE, "file.password.open", "打开有密码的文件", &["F06"], R4, Command),
    item(FILE, "file.password.set", "设置、更改和解除密码", &["F06"], R4, Command),
    item(FILE, "file.preflight", "交付前检查", &["F15"], R4, Command),
    item(FILE, "file.print", "分页打印", &["P12"], R4, System),

    // ---- 编辑 ----
    item(EDIT, "edit.undo", "撤销", &["E03"], R1, Command),
    item(EDIT, "edit.redo", "重做", &["E03"], R1, Command),
    item(EDIT, "edit.cut", "剪切", &["E04"], R2, Command),
    item(EDIT, "edit.copy", "复制", &["E04"], R2, Command),
    item(EDIT, "edit.paste", "粘贴", &["E04"], R2, Command),
    item(EDIT, "edit.duplicate", "重复", &["E04"], R2, Command),
    item(EDIT, "edit.select.box", "框选与多选", &["E04"], R2, Window),
    item(EDIT, "doc.search", "查找", &["E06"], R2, Command),
    item(EDIT, "edit.replace", "替换", &["E06"], R2, Command),
    item(EDIT, "edit.filter", "按标签、标记、任务过滤", &["E06"], R2, Command),
    item(EDIT, "doc.stats", "文档信息与主题计数", &["E06"], R2, Command),

    // ---- 主题 ----
    item(TOPIC, "topic.addChild", "插入子主题（Tab）", &["E01"], R1, Command),
    item(TOPIC, "topic.addSibling", "插入同级主题（Enter）", &["E01"], R1, Command),
    item(TOPIC, "topic.setTitle", "修改标题", &["E01"], R1, Command),
    item(TOPIC, "topic.delete", "删除主题", &["E08"], R1, Command),
    item(TOPIC, "topic.move", "移动主题、改变层级和顺序", &["E03"], R1, Command),
    item(TOPIC, "topic.setFolded", "折叠与展开", &["E05"], R1, Command),
    item(TOPIC, "topic.editInline", "画布内文字编辑与中文输入法", &["E02"], R1, Window),
    item(TOPIC, "topic.drag", "拖放分支（显示插入位置）", &["E03"], R1, Window),
    item(TOPIC, "topic.navigate", "方向键导航", &["E01"], R1, Window),
    item(TOPIC, "topic.addParent", "插入父主题", &["E08"], R2, Command),
    item(TOPIC, "topic.deleteKeepChildren", "删除主题并保留子主题", &["E08"], R2, Command),
    item(TOPIC, "topic.promote", "提升级别", &["E08"], R2, Command),
    item(TOPIC, "topic.float", "分离为自由主题", &["E08"], R2, Command),
    item(TOPIC, "topic.merge", "合并主题", &["E08"], R2, Command),
    item(TOPIC, "topic.sort", "排序子主题", &["E08"], R2, Command),
    item(TOPIC, "topic.get", "主题详情（供脚本和 Agent 查询）", &["A04"], R1, Command),

    // ---- 插入 ----
    item(INSERT, "insert.floating", "自由主题与对齐", &["E09"], R2, Command),
    item(INSERT, "insert.relationship", "关系线", &["E10"], R2, Command),
    item(INSERT, "insert.boundary", "外框", &["E11"], R2, Command),
    item(INSERT, "insert.summary", "概要", &["E11"], R2, Command),
    item(INSERT, "insert.callout", "标注", &["E12"], R2, Command),
    item(INSERT, "insert.label", "标签", &["E12"], R2, Command),
    item(INSERT, "insert.marker", "标记与优先级", &["E12"], R2, Command),
    item(INSERT, "insert.numbering", "自动编号", &["E12"], R2, Command),
    item(INSERT, "insert.note", "备注", &["E14"], R2, Command),
    item(INSERT, "insert.richText", "行内样式、列表与链接", &["E14"], R2, Command),
    item(INSERT, "insert.image", "图片", &["E15"], R2, Command),
    item(INSERT, "insert.attachment", "附件", &["E15"], R2, Command),
    item(INSERT, "insert.link.topic", "主题链接与画布链接", &["E16"], R2, Command),
    item(INSERT, "insert.link.external", "网页、本地文件和文件夹链接", &["E16"], R2, Command),
    item(INSERT, "insert.task", "待办与计划任务", &["P01"], R2, Command),
    item(INSERT, "insert.zone", "区域 Zone", &["E13"], R3, Command),
    item(INSERT, "insert.equation", "公式", &["E17"], R3, Command),
    item(INSERT, "insert.audioNote", "语音备注", &["E17"], R3, System),
    item(INSERT, "insert.webCard", "网址预览卡片", &["E18"], R3, Command),

    // ---- 结构 ----
    item(STRUCTURE, "structure.mindMap", "思维导图", &["L01"], R1, Layout),
    item(STRUCTURE, "structure.logic.right", "逻辑图（向右）", &["L02"], R2, Layout),
    item(STRUCTURE, "structure.logic.left", "逻辑图（向左）", &["L02"], R2, Layout),
    item(STRUCTURE, "structure.orgChart", "组织结构图", &["L04"], R2, Layout),
    item(STRUCTURE, "structure.brace", "括号图", &["L03"], R3, Layout),
    item(STRUCTURE, "structure.tree", "树形图", &["L05"], R3, Layout),
    item(STRUCTURE, "structure.timeline", "时间轴", &["L06"], R3, Layout),
    item(STRUCTURE, "structure.fishbone", "鱼骨图", &["L07"], R3, Layout),
    item(STRUCTURE, "structure.treeTable", "树型表格", &["L08"], R3, Layout),
    item(STRUCTURE, "structure.matrix", "矩阵", &["L09"], R3, Layout),
    item(STRUCTURE, "structure.grid", "网格", &["L10"], R3, Layout),
    item(STRUCTURE, "structure.set", "切换结构（含子树混用）", &["L11"], R2, Command),

    // ---- 样式 ----
    item(STYLE, "style.text", "字体、字号、颜色、粗体", &["L12"], R2, Command),
    item(STYLE, "style.shape", "节点形状与边框", &["L12"], R2, Command),
    item(STYLE, "style.line", "连线样式与分支配色", &["L12"], R2, Command),
    item(STYLE, "style.background", "背景与点阵", &["L12"], R2, Command),
    item(STYLE, "style.appearance", "深浅色外观", &["Q03"], R2, Window),
    item(STYLE, "style.theme.apply", "应用主题与配色", &["L13"], R3, Command),
    item(STYLE, "style.theme.custom", "自定义主题、导入导出", &["L13"], R3, Command),
    item(STYLE, "style.copy", "样式刷与更新同类样式", &["L13"], R3, Command),
    item(STYLE, "style.template", "模板", &["L13"], R3, Command),
    item(STYLE, "style.spacing", "分支间距、主题宽度与手动位置", &["L14"], R3, Command),

    // ---- 视图 ----
    item(VIEW, "view.zoom", "滚轮与触控板缩放", &["E05"], R1, Window),
    item(VIEW, "view.pan", "平移画布", &["E05"], R1, Window),
    item(VIEW, "view.fit", "适应屏幕与定位当前主题", &["E05"], R1, Window),
    item(VIEW, "doc.outline", "大纲（读取）", &["L15"], R2, Command),
    item(VIEW, "view.outline", "大纲视图内编辑", &["L15"], R2, Window),
    item(VIEW, "view.branchOnly", "只看分支", &["E06"], R2, Window),
    item(VIEW, "view.panels", "格式侧栏与浮动工具条", &["L17"], R2, Window),
    item(VIEW, "view.commandSearch", "命令搜索", &["L17"], R2, Window),
    item(VIEW, "view.shortcuts", "快捷键与重绑定", &["Q03"], R2, Window),
    item(VIEW, "view.zen", "专注模式", &["L16"], R3, Window),
    item(VIEW, "view.quickEntry", "快速录入", &["L16"], R3, Window),

    // ---- 画布 ----
    item(SHEET, "sheet.add", "新建画布", &["E07"], R1, Command),
    item(SHEET, "sheet.rename", "重命名画布", &["E07"], R1, Command),
    item(SHEET, "sheet.remove", "删除画布", &["E07"], R1, Command),
    item(SHEET, "sheet.reorder", "调整画布顺序", &["E07"], R1, Command),
    item(SHEET, "sheet.duplicate", "复制画布", &["E07"], R2, Command),

    // ---- 导入导出 ----
    item(EXCHANGE, "file.export.png", "导出 PNG", &["P09"], R1, Command),
    item(EXCHANGE, "file.export.svg", "导出 SVG", &["P10"], R3, Command),
    item(EXCHANGE, "file.export.pdf", "导出矢量 PDF", &["P10"], R3, Command),
    item(EXCHANGE, "file.export.jpeg", "导出 JPEG", &["P10"], R3, Command),
    item(EXCHANGE, "file.export.snapshot", "图示快照", &["P11"], R3, Window),
    item(EXCHANGE, "file.export.markdown", "导出 Markdown", &["P13"], R2, Command),
    item(EXCHANGE, "file.import.markdown", "导入 Markdown", &["P13"], R2, Command),
    item(EXCHANGE, "file.exchange.opml", "OPML 导入导出", &["P14"], R3, Command),
    item(EXCHANGE, "file.exchange.text", "TextBundle 与纯文本", &["P14"], R3, Command),
    item(EXCHANGE, "file.export.docx", "导出 Word", &["P15"], R4, Command),
    item(EXCHANGE, "file.export.xlsx", "导出 Excel", &["P15"], R4, Command),
    item(EXCHANGE, "file.export.pptx", "导出 PowerPoint", &["P15"], R4, Command),
    item(EXCHANGE, "file.import.docx", "导入 Word", &["P15"], R4, Command),
    item(EXCHANGE, "file.import.otherMaps", "导入其他导图软件的文件", &["P16"], R4, Command),

    // ---- 项目与演讲 ----
    item(PROJECT, "task.calendar", "工作日历", &["P02"], R4, Command),
    item(PROJECT, "task.gantt", "甘特图", &["P03"], R4, Window),
    item(PROJECT, "task.dependency", "任务依赖", &["P04"], R4, Command),
    item(PROJECT, "task.export", "导出任务（CSV、XLSX、ICS）", &["P05"], R4, Command),
    item(PROJECT, "pitch.generate", "自动分镜与排序", &["P06"], R3, Command),
    item(PROJECT, "pitch.present", "演讲者视图", &["P07"], R3, Window),
    item(PROJECT, "pitch.export", "演讲导出 PPTX", &["P08"], R4, Command),

    // ---- 协作 ----
    item(TEAM, "sync.space", "私有空间", &["C01"], R5, Service),
    item(TEAM, "sync.device", "设备同步与历史版本", &["C02"], R5, Service),
    item(TEAM, "collab.realtime", "实时协作编辑", &["C03"], R5, Service),
    item(TEAM, "collab.comment", "批注、提及与跟随", &["C04"], R5, Service),
    item(TEAM, "share.link", "分享链接与公开展示", &["C05"], R5, Service),
    item(TEAM, "team.manage", "团队与权限管理", &["C06"], R5, Service),
    item(TEAM, "team.migrate", "旧工作区迁移", &["C07"], R5, Service),

    // ---- AI 与自动化 ----
    item(AI, "ai.settings", "模型与隐私设置", &["A01"], R5, Window),
    item(AI, "ai.generate", "从资料生成导图", &["A02"], R5, Command),
    item(AI, "ai.agent", "选区 Agent（预览、部分接受、撤销）", &["A03"], R5, Command),
    item(AI, "agent.mcp", "MCP 服务", &["A04"], R5, Command),
    item(AI, "agent.integrations", "外部集成", &["A05"], R5, Service),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_well_formed() {
        let mut seen = HashSet::new();
        for item in items() {
            assert!(seen.insert(item.id), "清单里有重复的 ID：{}", item.id);
            assert!(
                item.id.contains('.')
                    && item
                        .id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.'),
                "ID 格式不对：{}",
                item.id
            );
            assert!(!item.accept.is_empty(), "{} 没有关联验收编号", item.id);
        }
    }
}
