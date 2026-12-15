//! 量出每个主题的盒子，并把可见的主题按先序排好。用显式栈，深树不会耗尽调用栈。

use crate::{Metrics, Placed, Rect, Side, TextMeasurer};
use mm_model::{Document, TopicKey};
use mm_style::SheetStyles;

pub(crate) struct Tree {
    /// 先序排列。子主题的下标一定大于父主题。
    pub nodes: Vec<Placed>,
    /// 每个节点可见的子主题在 `nodes` 里的下标。
    pub children: Vec<Vec<usize>>,
    pub skipped_aux: usize,
}

pub(crate) fn measure(
    doc: &Document,
    root: TopicKey,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
    styles: &SheetStyles,
) -> Tree {
    let mut tree = Tree {
        nodes: Vec::new(),
        children: Vec::new(),
        skipped_aux: 0,
    };
    let mut stack: Vec<(TopicKey, Option<usize>, usize)> = vec![(root, None, 0)];
    while let Some((key, parent, depth)) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let Some(style) = styles.topic(key).cloned() else {
            continue;
        };
        let font_size = style.font_size;
        let (pad_x, pad_y) = crate::padding(&style, styles.builtin_theme, metrics);
        let text = measurer.measure(topic.title_str(), font_size);
        // 外形有斜边或弧线时盒子要更大，文字居中，内边距按最终的盒子重算。
        let (w, h) = crate::draw::grow(
            style.shape,
            (text.w + pad_x * 2.0).max(metrics.min_width),
            text.h + pad_y * 2.0,
        );
        let (pad_x, pad_y) = ((w - text.w) / 2.0, (h - text.h) / 2.0);
        let index = tree.nodes.len();
        let hidden = if topic.folded {
            doc.walk(key).count() - 1
        } else {
            tree.skipped_aux += topic
                .aux()
                .iter()
                .flat_map(|g| &g.items)
                .map(|&k| doc.walk(k).count())
                .sum::<usize>();
            0
        };
        tree.nodes.push(Placed {
            topic: key,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            depth,
            side: Side::Center,
            grow: Side::Right,
            font_size,
            pad_x,
            pad_y,
            style,
            parent,
            hidden,
        });
        tree.children.push(Vec::new());
        if let Some(parent) = parent {
            tree.children[parent].push(index);
        }
        if !topic.folded {
            // 倒序入栈，出栈时就是文档里的顺序。
            for &child in topic.children().iter().rev() {
                stack.push((child, Some(index), depth + 1));
            }
        }
    }
    tree
}
