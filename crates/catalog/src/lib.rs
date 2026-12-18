//! 功能清单：对标软件的每一个功能，以及它在我们这里由哪条命令实现。
//!
//! 清单的来源是 `docs/inventory/功能清单.tsv`，那是对照原版逐项盘点出来的，
//! 一行是一个用户能单独触发的操作或能单独调整的属性。本模块只负责读它，
//! 并补上两样它没有的东西：
//! - [`VIA`]：清单项和引擎命令的对应关系（名字不同，或一条命令实现多个清单项）；
//! - [`ENGINE_ONLY`]：原版没有、但脚本和 Agent 需要的查询命令。
//!
//! 加功能时不改这里的清单内容；清单项的名称、套餐档位有误时改 tsv。

use std::sync::OnceLock;

const INVENTORY: &str = include_str!("../../../docs/inventory/功能清单.tsv");

/// 清单项靠什么实现，决定它能不能在没有窗口的情况下做和测。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// 引擎命令，可以无界面执行和测试。
    Command,
    /// 一类结构的自动布局。
    Layout,
    /// 只存在于窗口里的交互和显示。
    Window,
    /// 依赖操作系统的能力（打印等）。
    System,
    /// 依赖联网服务（账号、云端、协作、AI）。
    Service,
}

/// 原版把这个功能放在哪一档套餐。我们全部免费，这一列只用来回答
/// 「付费功能做了多少」。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Free,
    /// 免费能用但有限制（数量、水印、点数等），限制写在 [`Item::tier_note`]。
    FreeLimited,
    Pro,
    ProPlus,
    /// 购买入口、系统菜单项，或档位跟随其他项。
    NotApplicable,
}

impl Tier {
    pub const ALL: [Tier; 5] = [
        Tier::Free,
        Tier::FreeLimited,
        Tier::Pro,
        Tier::ProPlus,
        Tier::NotApplicable,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tier::Free => "Free",
            Tier::FreeLimited => "Free（有限制）",
            Tier::Pro => "Pro",
            Tier::ProPlus => "Pro+",
            Tier::NotApplicable => "不适用",
        }
    }

    fn parse(text: &str) -> Tier {
        if text.starts_with("Pro+") {
            Tier::ProPlus
        } else if text.starts_with("Pro") {
            Tier::Pro
        } else if text == "Free" {
            Tier::Free
        } else if text.starts_with("Free") {
            Tier::FreeLimited
        } else {
            Tier::NotApplicable
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub group: &'static str,
    pub id: &'static str,
    pub title: &'static str,
    pub english: &'static str,
    pub tier: Tier,
    /// 盘点时写下的档位原文，含限制说明。
    pub tier_note: &'static str,
    /// 原版在 macOS 上的默认快捷键。
    pub shortcut: &'static str,
    pub reach: Reach,
}

/// 清单项由哪条引擎命令实现。不在表里的，命令和清单项同名。
///
/// 只有命令**完整**实现了清单项的行为才能登记。例如原版的「查找与替换」
/// 不能登记到只会查找的 `doc.search` 上。
pub const VIA: &[(&str, &str)] = &[
    ("file.newBlank", "file.new"),
    ("sheet.new", "sheet.add"),
    ("sheet.delete", "sheet.remove"),
    ("topic.addSiblingAfter", "topic.addSibling"),
    ("topic.addSiblingBefore", "topic.addSibling"),
    ("edit.delete", "topic.delete"),
    ("edit.editTitle", "topic.setTitle"),
    ("topic.dragMove", "topic.move"),
    ("view.toggleFold", "topic.setFolded"),
    ("export.svg", "file.export.svg"),
    ("outline.fold", "topic.setFolded"),
    ("outline.editText", "topic.setTitle"),
    ("insert.numbering", "numbering.setPattern"),
    ("numbering.arabic", "numbering.setPattern"),
    ("numbering.alphaUpper", "numbering.setPattern"),
    ("numbering.alphaLower", "numbering.setPattern"),
    ("numbering.roman", "numbering.setPattern"),
];

const SCRIPTING: &str = "脚本与 Agent";

/// 原版没有对应项、专供脚本和 Agent 使用的命令。
const ENGINE_ONLY: &[(&str, &str, &str)] = &[
    ("doc.stats", "文档概况", "Document stats"),
    ("doc.outline", "读取大纲", "Read outline"),
    ("doc.search", "按文字查找主题", "Search topics"),
    ("topic.get", "读取主题详情", "Get topic"),
    (
        "ai.provider",
        "配置开放 AI 模型提供方",
        "Configure Open AI Provider",
    ),
];

/// 实现某个清单项的命令 ID。
pub fn command_for(item: &str) -> &str {
    VIA.iter()
        .find(|(from, _)| *from == item)
        .map_or(item, |(_, command)| command)
}

fn reach_of(group: &str) -> Reach {
    match group {
        "分享与协作" | "AI" | "帮助与账号" => Reach::Service,
        "应用" | "窗口" | "视图" | "ZEN" | "设置" | "主页" | "选择" => Reach::Window,
        "打印" => Reach::System,
        "结构" => Reach::Layout,
        _ => Reach::Command,
    }
}

/// 全部清单项，顺序和 tsv 一致，脚本专用的排在最后。
pub fn items() -> &'static [Item] {
    static ITEMS: OnceLock<Vec<Item>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        let mut items: Vec<Item> = INVENTORY
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut cells = line.split('\t');
                let group = cells.next()?;
                let id = cells.next()?;
                let title = cells.next()?;
                let english = cells.next()?;
                let tier_note = cells.next()?;
                let shortcut = cells.next()?;
                Some(Item {
                    group,
                    id,
                    title,
                    english,
                    tier: Tier::parse(tier_note),
                    tier_note,
                    shortcut,
                    reach: reach_of(group),
                })
            })
            .collect();
        items.extend(ENGINE_ONLY.iter().map(|(id, title, english)| Item {
            group: SCRIPTING,
            id,
            title,
            english,
            tier: Tier::NotApplicable,
            tier_note: "原版没有",
            shortcut: "",
            reach: Reach::Command,
        }));
        items
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_inventory_row_is_read_and_ids_are_unique() {
        let rows = INVENTORY.lines().skip(1).filter(|l| !l.is_empty()).count();
        assert_eq!(items().len(), rows + ENGINE_ONLY.len(), "有行的列数不对");

        let mut seen = HashSet::new();
        for item in items() {
            assert!(seen.insert(item.id), "清单里有重复的 ID：{}", item.id);
            assert!(
                item.id.contains('.') && !item.id.contains(' ') && !item.title.is_empty(),
                "清单项不完整：{}",
                item.id
            );
        }
        for (from, _) in VIA {
            assert!(seen.contains(from), "VIA 里的 {from} 不在清单里");
        }
    }
}
