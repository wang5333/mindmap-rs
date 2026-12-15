//! 文本类导出共用的遍历：只走普通子主题，按先序，显式栈。

use mm_model::{Document, Topic, TopicKey};

/// 一次导出的结果和统计。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TextExport {
    pub text: String,
    /// 导出的主题数。
    pub topics: usize,
    /// 没有导出的非普通子主题（自由主题、概要、标注等），连同它们的子树。
    pub skipped_topics: usize,
    /// 备注只有富文本、没有纯文本，因而没有导出备注的主题数。
    pub skipped_rich_notes: usize,
}

pub(crate) enum Event<'a> {
    /// 进入一个主题：主题、深度（起点为 0）、备注的纯文本。
    Enter(&'a Topic, usize, Option<&'a str>),
    /// 一个有普通子主题的主题，子树已经全部访问完。值是它的深度。
    Leave(usize),
}

/// 遍历 `root` 下的普通子主题。
pub(crate) fn walk<'a>(
    doc: &'a Document,
    root: TopicKey,
    stats: &mut TextExport,
    mut visit: impl FnMut(Event<'a>),
) {
    enum Step {
        Enter(TopicKey, usize),
        Leave(usize),
    }
    let mut stack = vec![Step::Enter(root, 0)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Enter(key, depth) => {
                let Some(topic) = doc.topic(key) else {
                    continue;
                };
                stats.topics += 1;
                for group in topic.aux() {
                    for &item in &group.items {
                        stats.skipped_topics += doc.walk(item).count();
                    }
                }
                let note = plain_note(topic);
                let rich = topic.extra.get("notes").is_some_and(|notes| {
                    ["realHTML", "ops", "html"]
                        .iter()
                        .any(|k| notes.get(k).is_some())
                });
                if note.is_none() && rich {
                    stats.skipped_rich_notes += 1;
                }
                visit(Event::Enter(topic, depth, note));
                if !topic.children().is_empty() {
                    stack.push(Step::Leave(depth));
                    for &child in topic.children().iter().rev() {
                        stack.push(Step::Enter(child, depth + 1));
                    }
                }
            }
            Step::Leave(depth) => visit(Event::Leave(depth)),
        }
    }
}

/// 备注的纯文本（`notes.plain.content`，docs/format/02 §10）。
fn plain_note(topic: &Topic) -> Option<&str> {
    topic
        .extra
        .get("notes")?
        .get("plain")?
        .get("content")?
        .as_str()
        .filter(|text| !text.trim().is_empty())
}
