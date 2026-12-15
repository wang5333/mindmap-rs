//! 水平方向的树形排布，思维导图和逻辑图共用。
//!
//! 先量每个主题的尺寸，再自底向上汇总每棵子树占用的高度，最后自顶向下分配位置。
//! 三步都用显式栈或顺序扫描，深树不会耗尽调用栈。

use crate::{Metrics, Placed, Rect, Side, TextMeasurer};
use mm_model::{Document, TopicKey};
use mm_style::SheetStyles;

pub(crate) struct Tree {
    /// 先序排列。子主题的下标一定大于父主题。
    pub nodes: Vec<Placed>,
    /// 每个节点可见的子主题在 `nodes` 里的下标。
    children: Vec<Vec<usize>>,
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

pub(crate) fn arrange_logic_right(tree: &mut Tree, metrics: &Metrics) {
    if tree.nodes.is_empty() {
        return;
    }
    let extents = extents(tree, metrics);
    center_root(tree);
    let kids = tree.children[0].clone();
    place_side(tree, &extents, &kids, Side::Right, metrics);
}

/// 一级分支前一半放右边，后一半放左边，都从上往下排。
/// 这是暂定的分配方式，还没有对照原版的分配规则。
pub(crate) fn arrange_mind_map(tree: &mut Tree, metrics: &Metrics) {
    if tree.nodes.is_empty() {
        return;
    }
    let extents = extents(tree, metrics);
    center_root(tree);
    let kids = tree.children[0].clone();
    let (right, left) = kids.split_at(kids.len().div_ceil(2));
    place_side(tree, &extents, right, Side::Right, metrics);
    place_side(tree, &extents, left, Side::Left, metrics);
}

fn center_root(tree: &mut Tree) {
    let root = &mut tree.nodes[0].rect;
    root.x = -root.w / 2.0;
    root.y = -root.h / 2.0;
}

/// 每棵子树在垂直方向占用的高度。子主题的下标更大，所以倒序扫描一遍即可。
fn extents(tree: &Tree, metrics: &Metrics) -> Vec<f32> {
    let mut extents = vec![0.0f32; tree.nodes.len()];
    for index in (0..tree.nodes.len()).rev() {
        extents[index] =
            tree.nodes[index]
                .rect
                .h
                .max(block_height(&extents, &tree.children[index], metrics));
    }
    extents
}

fn block_height(extents: &[f32], kids: &[usize], metrics: &Metrics) -> f32 {
    let total: f32 = kids.iter().map(|&k| extents[k]).sum();
    total + metrics.sibling_gap * kids.len().saturating_sub(1) as f32
}

/// 把中心主题某一侧的一级分支连同它们的子树排好。
fn place_side(
    tree: &mut Tree,
    extents: &[f32],
    first_level: &[usize],
    side: Side,
    metrics: &Metrics,
) {
    // 待处理：(父节点, 它在这一侧要排的子节点)。
    let mut stack: Vec<(usize, Vec<usize>)> = vec![(0, first_level.to_vec())];
    while let Some((parent, kids)) = stack.pop() {
        let anchor = tree.nodes[parent].rect;
        let mut top = anchor.center_y() - block_height(extents, &kids, metrics) / 2.0;
        for kid in kids {
            let node = &mut tree.nodes[kid];
            node.side = side;
            node.rect.x = match side {
                Side::Left => anchor.x - metrics.level_gap - node.rect.w,
                _ => anchor.right() + metrics.level_gap,
            };
            node.rect.y = top + (extents[kid] - node.rect.h) / 2.0;
            top += extents[kid] + metrics.sibling_gap;
            let grandkids = tree.children[kid].clone();
            if !grandkids.is_empty() {
                stack.push((kid, grandkids));
            }
        }
    }
}
