//! 原版行为对照。
//!
//! `conformance/cases/` 里每个用例写的是「原版 Xmind 在这个操作之后文档变成什么样」，
//! 依据是 `docs/observed/` 的实测记录。这里用我们自己的命令重做同样的操作，
//! 逐条比对，生成 `docs/conformance.md`：
//! - 「一致」：全部步骤执行成功，全部预期成立；
//! - 「不一致」：命令都在，但结果和原版不同（或命令拒绝执行）；
//! - 「未接通」：用例用到的命令还没有登记。
//!
//! 文件是生成的，不能手改。`--check` 用在总检查里：报告过期，或者
//! `conformance/locked.txt` 里登记过的用例不再一致，都算失败。
//!
//! 用例格式见 `conformance/README.md`。

use crate::Result;
use mm_session::{Args, CommandError, Session};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

const CASES: &str = "conformance/cases";
const FIXTURES: &str = "conformance/fixtures";
const LOCKED: &str = "conformance/locked.txt";
const OUTPUT: &str = "docs/conformance.md";

/// 用例里生成的 ID 固定，报告才能逐字复现。
const SEED: u64 = 1;

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Match,
    Differ(String),
    NotWired(String),
}

impl Verdict {
    fn label(&self) -> &'static str {
        match self {
            Self::Match => "一致",
            Self::Differ(_) => "不一致",
            Self::NotWired(_) => "未接通",
        }
    }

    fn reason(&self) -> &str {
        match self {
            Self::Match => "",
            Self::Differ(why) | Self::NotWired(why) => why,
        }
    }
}

struct Step {
    run: String,
    args: Args,
    /// 原版在这里什么都不做时，我们的命令拒绝执行也算对。
    may_refuse: bool,
}

struct Case {
    id: String,
    title: String,
    /// 原版的命令 ID，只用来回查实测记录。
    original: String,
    source: String,
    trust: String,
    note: String,
    fixture: String,
    steps: Vec<Step>,
    expect: Vec<Value>,
}

struct Group {
    file: String,
    title: String,
    cases: Vec<Case>,
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let check = args.iter().any(|a| a == "--check");
    let lock = args.iter().any(|a| a == "--lock");
    let filter: Vec<&str> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(String::as_str)
        .collect();

    let fixtures = read_fixtures(&root.join(FIXTURES))?;
    let groups = read_groups(&root.join(CASES))?;
    let mut results: BTreeMap<&str, Verdict> = BTreeMap::new();
    for case in groups.iter().flat_map(|g| &g.cases) {
        let verdict = evaluate(case, &fixtures)?;
        if results.insert(&case.id, verdict).is_some() {
            return Err(format!("用例 ID 重复：{}", case.id).into());
        }
    }

    // 给了筛选词时只打印，不写文件：开发某一项功能时用。
    if !filter.is_empty() {
        for case in groups.iter().flat_map(|g| &g.cases) {
            if !filter.iter().any(|f| case.id.contains(f)) {
                continue;
            }
            let verdict = &results[case.id.as_str()];
            println!("{}　{}　{}", verdict.label(), case.id, case.title);
            if !verdict.reason().is_empty() {
                println!("    {}", verdict.reason());
            }
        }
        return Ok(());
    }

    let locked_path = root.join(LOCKED);
    let mut locked = read_locked(&locked_path)?;
    if lock {
        let before = locked.len();
        for (id, verdict) in &results {
            if *verdict == Verdict::Match && !locked.iter().any(|l| l == id) {
                locked.push((*id).to_string());
            }
        }
        locked.sort();
        let mut text = String::from(
            "# 这些用例已经和原版记录一致，以后不许退步。由 `cargo xtask conform --lock` 追加，不要手删。\n",
        );
        for id in &locked {
            writeln!(text, "{id}")?;
        }
        std::fs::write(&locked_path, text)?;
        println!(
            "✓ 锁定 {} 个用例（新增 {}）",
            locked.len(),
            locked.len() - before
        );
    }

    let report = render(&groups, &results, &locked);
    let output = root.join(OUTPUT);
    if check {
        let current = std::fs::read_to_string(&output).unwrap_or_default();
        if current != report {
            return Err(format!("{OUTPUT} 已过期，运行 `cargo xtask conform` 重新生成").into());
        }
    } else {
        std::fs::write(&output, &report)?;
    }

    let mut regressed = Vec::new();
    for id in &locked {
        match results.get(id.as_str()) {
            Some(Verdict::Match) => {}
            Some(other) => regressed.push(format!("{id}：{}，{}", other.label(), other.reason())),
            None => regressed.push(format!("{id}：用例不见了")),
        }
    }
    if !regressed.is_empty() {
        return Err(format!(
            "已锁定的用例退步了（{LOCKED}）：\n  {}",
            regressed.join("\n  ")
        )
        .into());
    }

    let count = |label: &str| results.values().filter(|v| v.label() == label).count();
    println!(
        "✓ 原版行为对照：{} 个用例，一致 {}，不一致 {}，未接通 {}",
        results.len(),
        count("一致"),
        count("不一致"),
        count("未接通")
    );
    Ok(())
}

// ── 读用例 ──────────────────────────────────────────────

fn read_json(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|e| format!("{}：{e}", path.display()).into())
}

fn json_files(dir: &Path) -> Result<Vec<std::path::PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}：{e}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn read_steps(value: Option<&Value>, at: &str) -> Result<Vec<Step>> {
    let list = value
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{at}：steps 必须是数组"))?;
    let mut steps = Vec::new();
    for step in list {
        let run = text_of(step, "run");
        if run.is_empty() {
            return Err(format!("{at}：每一步都要有 run（命令 ID）").into());
        }
        let args = match step.get("args") {
            None => Args::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err(format!("{at}：{run} 的 args 必须是对象").into()),
        };
        steps.push(Step {
            run,
            args,
            may_refuse: step.get("mayRefuse").and_then(Value::as_bool) == Some(true),
        });
    }
    Ok(steps)
}

fn read_fixtures(dir: &Path) -> Result<BTreeMap<String, Vec<Step>>> {
    let mut fixtures = BTreeMap::new();
    for path in json_files(dir)? {
        let value = read_json(&path)?;
        let name = stem(&path);
        let steps = read_steps(value.get("steps"), &format!("起始文档 {name}"))?;
        fixtures.insert(name, steps);
    }
    Ok(fixtures)
}

fn read_groups(dir: &Path) -> Result<Vec<Group>> {
    let mut groups = Vec::new();
    for path in json_files(dir)? {
        let value = read_json(&path)?;
        let file = stem(&path);
        let list = value
            .get("cases")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{file}.json：缺少 cases 数组"))?;
        let mut cases = Vec::new();
        for item in list {
            cases.push(read_case(item, &file)?);
        }
        groups.push(Group {
            title: text_of(&value, "title"),
            file,
            cases,
        });
    }
    Ok(groups)
}

fn read_case(item: &Value, file: &str) -> Result<Case> {
    let id = text_of(item, "id");
    let at = format!("{file}.json 的用例 {id}");
    let required = ["id", "title", "original", "source", "trust", "fixture"];
    for key in required {
        if text_of(item, key).is_empty() {
            return Err(format!("{at}：缺少 {key}").into());
        }
    }
    let trust = text_of(item, "trust");
    if !["A", "B", "D", "量"].contains(&trust.as_str()) {
        return Err(format!("{at}：trust 只能是 A、B、D 或 量").into());
    }
    let expect = item
        .get("expect")
        .and_then(Value::as_array)
        .filter(|list| !list.is_empty())
        .ok_or_else(|| format!("{at}：expect 至少要有一条预期"))?
        .clone();
    Ok(Case {
        steps: read_steps(item.get("steps"), &at)?,
        title: text_of(item, "title"),
        original: text_of(item, "original"),
        source: text_of(item, "source"),
        note: text_of(item, "note"),
        fixture: text_of(item, "fixture"),
        trust,
        expect,
        id,
    })
}

fn read_locked(path: &Path) -> Result<Vec<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect())
}

// ── 执行和比对 ──────────────────────────────────────────

/// 用例本身写错了（起始文档搭不起来、预期看不懂）返回 `Err`，这要修用例；
/// 其余情况都是一个判定结果。
fn evaluate(case: &Case, fixtures: &BTreeMap<String, Vec<Step>>) -> Result<Verdict> {
    let setup = fixtures
        .get(&case.fixture)
        .ok_or_else(|| format!("用例 {}：没有起始文档 {}", case.id, case.fixture))?;
    let mut session = Session::blank_seeded(SEED);
    for step in setup {
        let args = resolve_args(&session, &step.args)
            .map_err(|e| format!("起始文档 {}：{e}", case.fixture))?;
        session
            .run(&step.run, &args)
            .map_err(|e| format!("起始文档 {} 的 {} 失败：{e}", case.fixture, step.run))?;
    }
    let start = session.doc().clone();

    for (index, step) in case.steps.iter().enumerate() {
        let args = match resolve_args(&session, &step.args) {
            Ok(args) => args,
            Err(why) => {
                return Ok(Verdict::Differ(format!(
                    "第 {} 步 {}：{why}",
                    index + 1,
                    step.run
                )));
            }
        };
        match session.run(&step.run, &args) {
            Ok(_) => {}
            Err(CommandError::UnknownCommand(id)) => {
                return Ok(Verdict::NotWired(format!("没有命令 {id}")));
            }
            Err(_) if step.may_refuse => {}
            Err(error) => {
                return Ok(Verdict::Differ(format!(
                    "第 {} 步 {} 被拒绝：{error}",
                    index + 1,
                    step.run
                )));
            }
        }
    }

    for (index, expectation) in case.expect.iter().enumerate() {
        let verdict = check(&mut session, &start, expectation)
            .map_err(|e| format!("用例 {} 的第 {} 条预期：{e}", case.id, index + 1))?;
        if verdict != Verdict::Match {
            return Ok(verdict);
        }
    }
    Ok(Verdict::Match)
}

/// 参数里以 `@` 开头的字符串是主题标题，`#root` 是第一张画布的中心主题，换成主题 ID。
fn resolve_args(session: &Session, args: &Args) -> std::result::Result<Args, String> {
    let mut out = Args::new();
    for (name, value) in args {
        // 多选参数里的每个主题都按本步执行前的文档解析。
        let resolved = match value {
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| resolve(session, item))
                    .collect::<std::result::Result<_, _>>()?,
            ),
            _ => resolve(session, value)?,
        };
        out.insert(name.clone(), resolved);
    }
    Ok(out)
}

fn resolve(session: &Session, value: &Value) -> std::result::Result<Value, String> {
    let Some(text) = value.as_str() else {
        return Ok(value.clone());
    };
    if text == "#root" {
        return rows(session)
            .first()
            .map(|r| Value::String(r.id.clone()))
            .ok_or_else(|| "文档里没有画布".to_string());
    }
    let Some(title) = text.strip_prefix('@') else {
        return Ok(value.clone());
    };
    rows(session)
        .iter()
        .find(|r| r.title == title)
        .map(|r| Value::String(r.id.clone()))
        .ok_or_else(|| format!("找不到标题为「{title}」的主题"))
}

struct Row {
    id: String,
    title: String,
    line: String,
}

/// 第一张画布的全部主题，按大纲顺序。`line` 是用例里 `outline` 预期的写法：
/// 每深一层缩进两个空格；不是普通子主题的在标题后写 ` [类别]`；折叠的写 ` (折叠)`。
fn rows(session: &Session) -> Vec<Row> {
    let doc = session.doc();
    let Some(sheet) = doc.sheets().first() else {
        return Vec::new();
    };
    // 显式栈，先普通子主题、后其他类别，和 doc.outline 命令的顺序无关，只求稳定。
    let mut out = Vec::new();
    let mut stack = vec![(sheet.root, 0usize, String::new())];
    while let Some((key, depth, kind)) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let mut line = format!("{}{}", "  ".repeat(depth), topic.title_str());
        if !kind.is_empty() {
            let _ = write!(line, " [{kind}]");
        }
        if topic.folded {
            line.push_str(" (折叠)");
        }
        out.push(Row {
            id: topic.id.clone(),
            title: topic.title_str().to_string(),
            line,
        });
        for group in topic.aux().iter().rev() {
            for &item in group.items.iter().rev() {
                stack.push((item, depth + 1, group.kind.clone()));
            }
        }
        for &child in topic.children().iter().rev() {
            stack.push((child, depth + 1, String::new()));
        }
    }
    out
}

fn check(
    session: &mut Session,
    start: &mm_model::Document,
    expectation: &Value,
) -> std::result::Result<Verdict, String> {
    let differ = |why: String| Ok(Verdict::Differ(why));

    if let Some(lines) = expectation.get("outline") {
        let want: Vec<&str> = lines
            .as_array()
            .ok_or("outline 必须是字符串数组")?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let got: Vec<String> = rows(session).into_iter().map(|r| r.line).collect();
        let same = want.len() == got.len()
            && want.iter().zip(&got).all(|(w, g)| {
                // `*` 表示这一行的标题不限，只核对层级。
                let (w_body, g_body) = (w.trim_start(), g.trim_start());
                w.len() - w_body.len() == g.len() - g_body.len()
                    && (w_body == "*" || w_body == g_body)
            });
        return if same {
            Ok(Verdict::Match)
        } else {
            differ(format!(
                "大纲不同。原版：{}；我们：{}",
                want.iter()
                    .map(|l| l.trim_end())
                    .collect::<Vec<_>>()
                    .join(" / "),
                got.join(" / ")
            ))
        };
    }

    if let Some(count) = expectation.get("topics") {
        let want = count.as_u64().ok_or("topics 必须是数字")?;
        let got = rows(session).len() as u64;
        return if want == got {
            Ok(Verdict::Match)
        } else {
            differ(format!("主题数不同。原版 {want}，我们 {got}"))
        };
    }

    if expectation.get("unchanged").is_some() {
        return if session.doc().content_eq(start) {
            Ok(Verdict::Match)
        } else {
            differ("原版在这里不改文档，我们改了".into())
        };
    }

    if let Some(steps) = expectation.get("undo") {
        let steps = steps.as_u64().ok_or("undo 必须是数字")?;
        for _ in 0..steps {
            if let Err(error) = session.run("edit.undo", &Args::new()) {
                return differ(format!("原版撤销 {steps} 步还原，我们撤销不了：{error}"));
            }
        }
        return if session.doc().content_eq(start) {
            Ok(Verdict::Match)
        } else {
            differ(format!(
                "原版撤销 {steps} 步还原，我们撤销 {steps} 步后文档和开始时不同"
            ))
        };
    }

    if let Some(command) = expectation.get("query").and_then(Value::as_str) {
        let args = match expectation.get("args") {
            None => Args::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err("query 的 args 必须是对象".into()),
        };
        let args = match resolve_args(session, &args) {
            Ok(args) => args,
            Err(why) => return differ(why),
        };
        let result = match session.run(command, &args) {
            Ok(value) => value,
            Err(CommandError::UnknownCommand(id)) => {
                return Ok(Verdict::NotWired(format!("没有命令 {id}")));
            }
            Err(error) => return differ(format!("{command} 失败：{error}")),
        };
        return compare(
            session,
            &format!("{command} 的结果"),
            Some(&result),
            expectation,
        );
    }

    if let Some(field) = expectation.get("field").and_then(Value::as_str) {
        let of = expectation
            .get("of")
            .and_then(Value::as_str)
            .unwrap_or("#root");
        let doc = session.doc();
        let value = if of == "#sheet" {
            doc.sheets()
                .first()
                .and_then(|s| s.extra.get(field))
                .cloned()
        } else {
            let id = match resolve(session, &Value::String(of.to_string())) {
                Ok(id) => id,
                Err(why) => return differ(why),
            };
            id.as_str()
                .and_then(|id| doc.find(id))
                .and_then(|key| doc.topic(key))
                .and_then(|topic| topic.extra.get(field))
                .cloned()
        };
        return compare(
            session,
            &format!("{of} 的 {field}"),
            value.as_ref(),
            expectation,
        );
    }

    Err("看不懂这条预期，可用的写法见 conformance/README.md".into())
}

/// `at`（JSON 指针）定位之后，按 `equals`、`length`、`absent` 之一比较。
fn compare(
    session: &Session,
    what: &str,
    value: Option<&Value>,
    expectation: &Value,
) -> std::result::Result<Verdict, String> {
    let at = expectation.get("at").and_then(Value::as_str).unwrap_or("");
    let found = value.and_then(|v| v.pointer(at));
    let place = if at.is_empty() {
        what.to_string()
    } else {
        format!("{what} {at}")
    };
    let show = |v: Option<&Value>| v.map_or_else(|| "没有".to_string(), Value::to_string);

    if expectation.get("absent").and_then(Value::as_bool) == Some(true) {
        return Ok(if found.is_none_or(Value::is_null) {
            Verdict::Match
        } else {
            Verdict::Differ(format!("{place}：原版没有这一项，我们是 {}", show(found)))
        });
    }
    if let Some(length) = expectation.get("length") {
        let want = length.as_u64().ok_or("length 必须是数字")?;
        let got = found.and_then(Value::as_array).map(|a| a.len() as u64);
        return Ok(if got == Some(want) {
            Verdict::Match
        } else {
            Verdict::Differ(format!(
                "{place}：原版有 {want} 项，我们{}",
                got.map_or_else(|| "没有这个数组".to_string(), |n| format!("有 {n} 项"))
            ))
        });
    }
    if let Some(want) = expectation.get("equals") {
        // 预期值也可以写 @标题，表示「等于那个主题的 ID」。
        let want = match resolve(session, want) {
            Ok(want) => want,
            Err(why) => return Ok(Verdict::Differ(why)),
        };
        return Ok(if found == Some(&want) {
            Verdict::Match
        } else {
            Verdict::Differ(format!("{place}：原版是 {want}，我们是 {}", show(found)))
        });
    }
    Err("预期里要有 equals、length 或 absent 之一".into())
}

// ── 报告 ────────────────────────────────────────────────

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn render(groups: &[Group], results: &BTreeMap<&str, Verdict>, locked: &[String]) -> String {
    let total = results.len();
    let count = |label: &str| results.values().filter(|v| v.label() == label).count();
    let mut out = String::new();
    let _ = write!(
        out,
        "# 原版行为对照\n\n\
         > 本文件由 `cargo xtask conform` 生成，不要手改。用例在 `conformance/cases/`，写法见 [conformance/README.md](../conformance/README.md)。\n\n\
         每个用例写的是「原版 Xmind 做完这个操作之后文档是什么样」，依据是[原版实测记录](observed/README.md)。\
         这里用我们自己的命令重做一遍，逐条比对。\n\n\
         **「一致」只说明和别人测到的原版记录对得上，不等于[验收表](acceptance.md)里的「原版实测通过」。**\
         后者要我们自己在原版上验证。\n\n\
         | 结果 | 用例数 | 含义 |\n|---|---:|---|\n\
         | 一致 | {} | 步骤都能执行，预期全部成立 |\n\
         | 不一致 | {} | 命令都在，结果和原版记录不同，或命令拒绝执行 |\n\
         | 未接通 | {} | 用到的命令还没有登记 |\n\
         | 合计 | {total} | 其中 {} 个已锁定，退步会让总检查失败 |\n\n\
         可信度一栏：A 是命令前后文档差分得出的；B 是冒烟测试看到的（只知道主题数、标题、撤销）；\
         D 是界面探针；「量」是直接量到的数值。来源一栏指向实测记录里的章节。\n",
        count("一致"),
        count("不一致"),
        count("未接通"),
        locked.len(),
    );
    for group in groups {
        let _ = write!(
            out,
            "\n## {}\n\n用例文件：`conformance/cases/{}.json`\n\n\
             | 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |\n|---|---|---|---|---|---|---|\n",
            if group.title.is_empty() {
                &group.file
            } else {
                &group.title
            },
            group.file
        );
        for case in &group.cases {
            let verdict = &results[case.id.as_str()];
            let mut label = verdict.label().to_string();
            if locked.iter().any(|l| l == &case.id) {
                label.push_str("（已锁定）");
            }
            let mut why = verdict.reason().to_string();
            if !case.note.is_empty() {
                if !why.is_empty() {
                    why.push('。');
                }
                let _ = write!(why, "备注：{}", case.note);
            }
            let _ = writeln!(
                out,
                "| `{}` | {} | `{}` | {} | {} | {} | {} |",
                case.id,
                cell(&case.title),
                case.original,
                case.trust,
                label,
                cell(&why),
                cell(&case.source)
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixtures() -> BTreeMap<String, Vec<Step>> {
        let steps = json!([
            {"run": "topic.setTitle", "args": {"topic": "#root", "title": "根"}},
            {"run": "topic.addChild", "args": {"parent": "#root", "title": "甲"}},
            {"run": "topic.addChild", "args": {"parent": "#root", "title": "乙"}}
        ]);
        BTreeMap::from([("small".to_string(), read_steps(Some(&steps), "t").unwrap())])
    }

    fn verdict(steps: Value, expect: Value) -> Verdict {
        let case = read_case(
            &json!({
                "id": "t", "title": "t", "original": "x", "source": "s", "trust": "A",
                "fixture": "small", "steps": steps, "expect": expect
            }),
            "t",
        )
        .unwrap();
        evaluate(&case, &fixtures()).unwrap()
    }

    /// 运行器最容易出的毛病是什么都判「一致」。同一个操作，对的预期要过，错的预期要拦下。
    #[test]
    fn a_wrong_expectation_is_reported_and_a_right_one_passes() {
        let steps = json!([{"run": "topic.addChild", "args": {"parent": "@甲", "title": "丙"}}]);
        let right =
            json!([{"outline": ["根", "  甲", "    丙", "  乙"]}, {"topics": 4}, {"undo": 1}]);
        assert_eq!(verdict(steps.clone(), right), Verdict::Match);

        let wrong_place = json!([{"outline": ["根", "  甲", "  乙", "    丙"]}]);
        assert!(matches!(
            verdict(steps.clone(), wrong_place),
            Verdict::Differ(_)
        ));
        let wrong_depth = json!([{"outline": ["根", "  甲", "  *", "  乙"]}]);
        assert!(matches!(
            verdict(steps.clone(), wrong_depth),
            Verdict::Differ(_)
        ));
        let wrong_count = json!([{"topics": 5}]);
        assert!(matches!(verdict(steps, wrong_count), Verdict::Differ(_)));
    }

    /// 「还没做」和「做错了」要分开报，前者不该混进不一致里。
    #[test]
    fn a_missing_command_is_not_wired_rather_than_different() {
        let steps = json!([{"run": "no.such.command", "args": {}}]);
        assert!(matches!(
            verdict(steps, json!([{"unchanged": true}])),
            Verdict::NotWired(_)
        ));
        let query = json!([{"query": "no.such.query", "equals": 1}]);
        assert!(matches!(verdict(json!([]), query), Verdict::NotWired(_)));
    }

    /// 原版不改文档的操作：我们拒绝执行算对，悄悄改了文档算错。
    #[test]
    fn unchanged_accepts_a_refusal_but_not_an_edit() {
        let refused =
            json!([{"run": "topic.delete", "args": {"topic": "#root"}, "mayRefuse": true}]);
        assert_eq!(
            verdict(refused, json!([{"unchanged": true}])),
            Verdict::Match
        );
        let edited = json!([{"run": "topic.setTitle", "args": {"topic": "@甲", "title": "改"}}]);
        assert!(matches!(
            verdict(edited, json!([{"unchanged": true}])),
            Verdict::Differ(_)
        ));
    }

    /// 撤销步数是原版行为的一部分：两步操作撤销一步不能算还原。
    #[test]
    fn undo_counts_steps() {
        let steps = json!([
            {"run": "topic.setTitle", "args": {"topic": "@甲", "title": "一"}},
            {"run": "topic.setTitle", "args": {"topic": "@乙", "title": "二"}}
        ]);
        assert!(matches!(
            verdict(steps.clone(), json!([{"undo": 1}])),
            Verdict::Differ(_)
        ));
        assert_eq!(verdict(steps, json!([{"undo": 2}])), Verdict::Match);
    }

    /// 字段预期读的是会写进文件的原始字段，`@标题` 在预期值里也能用。
    #[test]
    fn fields_and_queries_are_compared_at_a_pointer() {
        let steps = json!([{"run": "insert.label", "args": {"topic": "@甲", "label": "急"}}]);
        let expect = json!([
            {"field": "labels", "of": "@甲", "at": "/0", "equals": "急"},
            {"field": "labels", "of": "@甲", "length": 1},
            {"field": "labels", "of": "@乙", "absent": true},
            {"query": "topic.get", "args": {"topic": "@甲"}, "at": "/parent", "equals": "@根"}
        ]);
        assert_eq!(verdict(steps.clone(), expect), Verdict::Match);
        let wrong = json!([{"field": "labels", "of": "@甲", "at": "/0", "equals": "缓"}]);
        assert!(matches!(verdict(steps, wrong), Verdict::Differ(_)));
    }
}
