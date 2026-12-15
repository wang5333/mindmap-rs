//! 功能对照清单。
//!
//! 把功能清单（`crates/catalog`，来自对原版的盘点）和实际的代码对照，生成
//! `docs/parity-checklist.md`：
//! - 「已接通」：命令注册表里有实现它的命令；
//! - 「有测试」：`crates/*/tests` 里有测试用到了这条命令；
//! - 「原版实测」：取自 `docs/acceptance.md`，只有真机验收后由人改动。
//!
//! 文件是生成的，不能手改。`--check` 用在总检查里，文件过期就失败。

use crate::Result;
use mm_catalog::{Item, Reach, Tier, command_for, items};
use mm_layout::Structure;
use mm_session::commands;
use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

const OUTPUT: &str = "docs/parity-checklist.md";

struct Acceptance {
    mac: String,
    windows: String,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Tested,
    Live,
    /// 一类结构里只实现了一部分方向或变体。不计入「已接通」。
    Partial,
    Missing,
    /// 要等桌面窗口、系统集成或联网服务，无界面阶段做不了。
    Later,
}

pub fn run(root: &Path, check: bool) -> Result<()> {
    let acceptance = read_acceptance(&root.join("docs/acceptance.md"))?;
    let tests = read_tests(&root.join("crates"))?;
    let structures: Vec<String> = Structure::ALL
        .iter()
        .map(|s| format!("structure.{}", s.name()))
        .collect();

    let state_of = |item: &Item| -> State {
        let command = command_for(item.id);
        if commands::find(command).is_some() {
            return if tests.contains(&format!("\"{command}\"")) {
                State::Tested
            } else {
                State::Live
            };
        }
        match item.reach {
            Reach::Command => State::Missing,
            // 清单里一类结构是一项（例如「逻辑图（向右/向左）」），我们按方向逐个实现。
            Reach::Layout => {
                let prefix = format!("{}.", item.id);
                if structures
                    .iter()
                    .any(|s| s == item.id || s.starts_with(&prefix))
                {
                    State::Partial
                } else {
                    State::Missing
                }
            }
            Reach::Window | Reach::System | Reach::Service => State::Later,
        }
    };

    // 清单和代码必须互相对得上。
    let mut problems = Vec::new();
    let implemented: HashSet<&str> = items().iter().map(|i| command_for(i.id)).collect();
    for command in commands::registry() {
        if !implemented.contains(command.id) {
            problems.push(format!(
                "命令 {} 没有对应的清单项：在 crates/catalog 的 VIA 里登记它实现的是哪一项",
                command.id
            ));
        }
        if !tests.contains(&format!("\"{}\"", command.id)) {
            problems.push(format!("命令 {} 没有任何测试用到它", command.id));
        }
    }
    for structure in &structures {
        let known = items().iter().any(|item| {
            item.reach == Reach::Layout
                && (structure == item.id || structure.starts_with(&format!("{}.", item.id)))
        });
        if !known {
            problems.push(format!("结构 {structure} 在功能清单里找不到所属的类别"));
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n  ").into());
    }

    let text = render(&acceptance, &structures, &state_of);
    let path = root.join(OUTPUT);
    if check {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            return Err(format!("{OUTPUT} 已过期，请运行 cargo xtask parity 并提交").into());
        }
        println!("✓ 功能对照清单是最新的");
    } else {
        std::fs::write(&path, text)?;
        println!("✓ 已生成 {OUTPUT}");
    }
    Ok(())
}

fn render(
    acceptance: &[Acceptance],
    structures: &[String],
    state_of: &dyn Fn(&Item) -> State,
) -> String {
    let all = items();
    let count = |list: &[&Item], state: State| list.iter().filter(|i| state_of(i) == state).count();
    let everything: Vec<&Item> = all.iter().collect();
    let tested = count(&everything, State::Tested);
    let live = tested + count(&everything, State::Live);
    let later = count(&everything, State::Later);
    let passed =
        |column: fn(&Acceptance) -> &str| acceptance.iter().filter(|a| column(a) == "通过").count();

    let mut out = String::new();
    // 写入 String 不会失败，忽略返回值。
    let _ = writeln!(
        out,
        "# 功能对照清单\n\n\
         > 本文件由 `cargo xtask parity` 生成，不要手改。数字只随代码、测试和真机验收变化。\n\n\
         清单共 **{}** 项，来自对原版 Xmind 27.01.05089 的[盘点](inventory/README.md)：\
         一项是一个用户能单独触发的操作，或一个能单独调整的属性。\
         其中 {later} 项要等桌面窗口、系统集成或联网服务，其余可以先做成引擎命令。\n\n\
         | 口径 | 进度 | 说明 |\n|---|---|---|\n\
         | 已接通 | {live} / {} | 有命令实现它。**只说明能调用，不说明行为和原版一致。** |\n\
         | 有测试 | {tested} / {} | 有自动测试用到。测试覆盖的是我们自己定义的行为。 |\n\
         | 原版实测通过（Mac） | {} / {} | 取自[验收表](acceptance.md)，需要真机和原版。 |\n\
         | 原版实测通过（Windows） | {} / {} | 同上。 |\n\n\
         结构按方向逐个实现，已有：{}。清单里一类结构只算一项，没做全的标「部分」，不计入已接通。\n\n\
         桌面窗口里已经能用的交互（选中、缩放、平移、大纲等）还没有登记成命令，\
         在这里仍然显示「待窗口」。\n",
        all.len(),
        all.len(),
        all.len(),
        passed(|a| &a.mac),
        acceptance.len(),
        passed(|a| &a.windows),
        acceptance.len(),
        structures
            .iter()
            .map(|s| format!("`{s}`"))
            .collect::<Vec<_>>()
            .join("、"),
    );

    let _ = writeln!(
        out,
        "## 按原版的套餐档位\n\n我们全部免费，这张表只回答「原版的付费功能做了多少」。\n\n\
         | 原版档位 | 项数 | 已接通 | 有测试 | 待窗口、系统或服务 |\n|---|---:|---:|---:|---:|"
    );
    for tier in Tier::ALL {
        let list: Vec<&Item> = all.iter().filter(|i| i.tier == tier).collect();
        let tested = count(&list, State::Tested);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            tier.name(),
            list.len(),
            tested + count(&list, State::Live),
            tested,
            count(&list, State::Later),
        );
    }

    let mut groups: Vec<&str> = Vec::new();
    for item in all {
        if !groups.contains(&item.group) {
            groups.push(item.group);
        }
    }
    let _ = writeln!(
        out,
        "\n## 按分组\n\n| 分组 | 项数 | 已接通 | 有测试 | 待窗口、系统或服务 |\n|---|---:|---:|---:|---:|"
    );
    for group in &groups {
        let list: Vec<&Item> = all.iter().filter(|i| i.group == *group).collect();
        let tested = count(&list, State::Tested);
        let _ = writeln!(
            out,
            "| {group} | {} | {} | {} | {} |",
            list.len(),
            tested + count(&list, State::Live),
            tested,
            count(&list, State::Later),
        );
    }

    let _ = writeln!(
        out,
        "\n## 明细\n\n状态：`有测试` 已接通且有测试　`已接通` 能调用但没有测试　`部分`　`未做`　\
         `待窗口` `待系统` `待服务` 无界面阶段做不了\n\n\
         「实现」一列是实现它的引擎命令，和清单项同名时不写。"
    );
    for group in &groups {
        let _ = writeln!(
            out,
            "\n### {group}\n\n| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |\n|---|---|---|---|---|---|"
        );
        for item in all.iter().filter(|i| i.group == *group) {
            let state = match (state_of(item), item.reach) {
                (State::Tested, _) => "有测试",
                (State::Live, _) => "已接通",
                (State::Partial, _) => "部分",
                (State::Missing, _) => "未做",
                (State::Later, Reach::System) => "待系统",
                (State::Later, Reach::Service) => "待服务",
                (State::Later, _) => "待窗口",
            };
            let command = command_for(item.id);
            let via = if command == item.id {
                String::new()
            } else {
                format!("`{command}`")
            };
            let _ = writeln!(
                out,
                "| {state} | {} | `{}` | {via} | {} | {} |",
                item.title.replace('|', "／"),
                item.id,
                item.tier_note.replace('|', "／"),
                item.shortcut.replace('|', "／"),
            );
        }
    }
    out
}

/// 读验收表里形如 `| F01 | R1 | 能力 | 验收动作 | Mac | Windows |` 的行。
fn read_acceptance(path: &Path) -> Result<Vec<Acceptance>> {
    let text = std::fs::read_to_string(path)?;
    let rows: Vec<Acceptance> = text
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line
                .trim()
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect();
            let [id, stage, _, _, mac, windows] = cells.as_slice() else {
                return None;
            };
            let is_id = id.len() == 3
                && id.starts_with(|c: char| c.is_ascii_uppercase())
                && id[1..].chars().all(|c| c.is_ascii_digit());
            (is_id && stage.starts_with('R')).then(|| Acceptance {
                mac: (*mac).into(),
                windows: (*windows).into(),
            })
        })
        .collect();
    if rows.is_empty() {
        return Err("docs/acceptance.md 里没有读到验收项".into());
    }
    Ok(rows)
}

/// 所有集成测试源码拼在一起，用来判断某个命令有没有被测试用到。
fn read_tests(crates: &Path) -> Result<String> {
    let mut text = String::new();
    let mut pending = Vec::new();
    for entry in std::fs::read_dir(crates)? {
        pending.push(entry?.path().join("tests"));
    }
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                text.push_str(&std::fs::read_to_string(&path)?);
            }
        }
    }
    Ok(text)
}
