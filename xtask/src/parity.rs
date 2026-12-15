//! 功能对照清单。
//!
//! 把功能清单（`crates/catalog`）和实际的代码对照，生成 `docs/parity-checklist.md`：
//! - 「已接通」：命令注册表里有这条命令，或布局层有这个结构；
//! - 「有测试」：`crates/*/tests` 里有测试用到了它；
//! - 「原版实测」：取自 `docs/acceptance.md`，只有真机验收后由人改动。
//!
//! 文件是生成的，不能手改。`--check` 用在总检查里，文件过期就失败。

use crate::Result;
use mm_catalog::{Item, Reach, Stage, items};
use mm_layout::Structure;
use mm_session::commands;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;
use std::path::Path;

const OUTPUT: &str = "docs/parity-checklist.md";

struct Acceptance {
    id: String,
    name: String,
    mac: String,
    windows: String,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Tested,
    Live,
    Missing,
    /// 要等桌面窗口、系统集成或联网服务，无界面阶段做不了。
    Later,
}

pub fn run(root: &Path, check: bool) -> Result<()> {
    let acceptance = read_acceptance(&root.join("docs/acceptance.md"))?;
    let tests = read_tests(&root.join("crates"))?;
    let live_structures: HashSet<String> = Structure::ALL
        .iter()
        .map(|s| format!("structure.{}", s.name()))
        .collect();

    let state_of = |item: &Item| -> State {
        let live = match item.reach {
            Reach::Command => commands::find(item.id).is_some(),
            Reach::Layout => live_structures.contains(item.id),
            Reach::Window | Reach::System | Reach::Service => return State::Later,
        };
        match (live, tests.contains(&format!("\"{}\"", item.id))) {
            (true, true) => State::Tested,
            (true, false) => State::Live,
            (false, _) => State::Missing,
        }
    };

    // 清单和代码必须互相对得上。
    let mut problems = Vec::new();
    let catalog_ids: HashSet<&str> = items().iter().map(|i| i.id).collect();
    for command in commands::registry() {
        if !catalog_ids.contains(command.id) {
            problems.push(format!(
                "命令 {} 没有登记到功能清单 crates/catalog",
                command.id
            ));
        }
    }
    for structure in &live_structures {
        if !catalog_ids.contains(structure.as_str()) {
            problems.push(format!("结构 {structure} 没有登记到功能清单"));
        }
    }
    for item in items() {
        for id in item.accept {
            if !acceptance.iter().any(|a| &a.id == id) {
                problems.push(format!(
                    "{} 关联的验收编号 {id} 不在 docs/acceptance.md 里",
                    item.id
                ));
            }
        }
        if item.reach == Reach::Command
            && commands::find(item.id).is_some()
            && !tests.contains(&format!("\"{}\"", item.id))
        {
            problems.push(format!("命令 {} 没有任何测试用到它", item.id));
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n  ").into());
    }

    let text = render(&acceptance, &state_of);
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

fn render(acceptance: &[Acceptance], state_of: &dyn Fn(&Item) -> State) -> String {
    let all = items();
    let count = |list: &[&Item], state: State| list.iter().filter(|i| state_of(i) == state).count();
    let everything: Vec<&Item> = all.iter().collect();
    let headless: Vec<&Item> = everything
        .iter()
        .copied()
        .filter(|i| matches!(i.reach, Reach::Command | Reach::Layout))
        .collect();
    let tested = count(&headless, State::Tested);
    let live = tested + count(&headless, State::Live);
    let passed =
        |column: fn(&Acceptance) -> &str| acceptance.iter().filter(|a| column(a) == "通过").count();

    let mut out = String::new();
    // 写入 String 不会失败，忽略返回值。
    let _ = writeln!(
        out,
        "# 功能对照清单\n\n\
         > 本文件由 `cargo xtask parity` 生成，不要手改。数字只随代码、测试和真机验收变化。\n\n\
         清单共 **{}** 项，其中 {} 项是引擎命令和布局结构，可以无界面实现和测试；\
         其余 {} 项要等桌面窗口、系统集成或联网服务。\n\n\
         | 口径 | 进度 | 说明 |\n|---|---|---|\n\
         | 已接通 | {live} / {} | 命令或结构已经存在。**只说明能调用，不说明行为和原版一致。** |\n\
         | 有测试 | {tested} / {} | 有自动测试用到。测试覆盖的是我们自己定义的行为。 |\n\
         | 原版实测通过（Mac） | {} / {} | 取自 [验收表](acceptance.md)，需要真机和原版。 |\n\
         | 原版实测通过（Windows） | {} / {} | 同上。 |\n\n\
         清单是按验收表拆出来的，还没有对照原版的菜单、右键菜单和快捷键逐项盘点，实际项数会比现在多。\n",
        all.len(),
        headless.len(),
        all.len() - headless.len(),
        headless.len(),
        headless.len(),
        passed(|a| &a.mac),
        acceptance.len(),
        passed(|a| &a.windows),
        acceptance.len(),
    );

    let _ = writeln!(
        out,
        "## 按阶段\n\n| 阶段 | 项数 | 已接通 | 有测试 | 待桌面端或服务 |\n|---|---:|---:|---:|---:|"
    );
    for stage in Stage::ALL {
        let list: Vec<&Item> = all.iter().filter(|i| i.stage == stage).collect();
        let tested = count(&list, State::Tested);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            stage.name(),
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
        "\n## 按分组\n\n| 分组 | 项数 | 已接通 | 有测试 | 待桌面端或服务 |\n|---|---:|---:|---:|---:|"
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
        "\n## 明细\n\n状态：`有测试` 已接通且有测试　`已接通` 能调用但没有测试　`未做`　`待窗口` `待系统` `待服务` 无界面阶段做不了"
    );
    for group in &groups {
        let _ = writeln!(
            out,
            "\n### {group}\n\n| 状态 | 功能 | 命令 | 验收 | 阶段 |\n|---|---|---|---|---|"
        );
        for item in all.iter().filter(|i| i.group == *group) {
            let state = match (state_of(item), item.reach) {
                (State::Tested, _) => "有测试",
                (State::Live, _) => "已接通",
                (State::Missing, _) => "未做",
                (State::Later, Reach::System) => "待系统",
                (State::Later, Reach::Service) => "待服务",
                (State::Later, _) => "待窗口",
            };
            let _ = writeln!(
                out,
                "| {state} | {} | `{}` | {} | {} |",
                item.title,
                item.id,
                item.accept.join(" "),
                item.stage.name(),
            );
        }
    }

    let covered: HashSet<&str> = all.iter().flat_map(|i| i.accept.iter().copied()).collect();
    let mut uncovered: BTreeMap<&str, &str> = BTreeMap::new();
    for row in acceptance {
        if !covered.contains(row.id.as_str()) {
            uncovered.insert(&row.id, &row.name);
        }
    }
    let _ = writeln!(
        out,
        "\n## 不对应具体命令的验收项\n\n这 {} 项是质量、发行和原厂核验要求，靠真机验收，不计入上面的进度。\n",
        uncovered.len()
    );
    for (id, name) in uncovered {
        let _ = writeln!(out, "- {id}　{name}");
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
            let [id, stage, name, _, mac, windows] = cells.as_slice() else {
                return None;
            };
            let is_id = id.len() == 3
                && id.starts_with(|c: char| c.is_ascii_uppercase())
                && id[1..].chars().all(|c| c.is_ascii_digit());
            (is_id && stage.starts_with('R')).then(|| Acceptance {
                id: (*id).into(),
                name: (*name).into(),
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
