//! 表格族布局：矩阵（spreadsheet）、树型表格（treetable）、网格（grid）。
//!
//! 三种结构共用一个表格求解器，规则和数值来自 docs/format/05 §9–§11，
//! 那份说明是读原版代码得出的，没有用原版样本核对过。
//! 表格里父子之间不画连线；格线几何输出在 [`crate::SheetLayout::table_cells`]。
//!
//! 坐标模型：engine 正常完成三遍排布（表格内的主题由本模块标为
//! `Family::Table`、不产生排位），之后本模块用求解器把每个表格主题的
//! 矩形改写到画布坐标。主题锚点 = 节点中心；表格左上角的位置由标题格里
//! 根节点的中心反推，保证根主题锚点留在画布原点。
//!
//! 如实记录的简化：
//! - 矩阵内容格宽按成员「分支盒宽」（节点盒与其子树的并）计算；
//!   孙主题的更深子树仍按普通结构（logic）在格内相对父主题排开，
//!   不再逐格收敛到分支盒左上角（docs §9.3 的精确堆叠规则只近似实现）。
//! - 树型表格中给后代单独指定的非表格结构仍铺进表格（按节点格处理）。
//! - 矩阵按列变体格内同标签主题横向排开（docs §9.3 注明是推断）。
//! - 网格头脑风暴的便签定宽（364/170）未强制，宽度仍按文字量出。

use crate::tidy::Tree;
use crate::{Rect, Structure};
use mm_model::{Document, TopicKey};

/// 一个表格单元（画布坐标），渲染层据此画格线。
#[derive(Clone, Debug, PartialEq)]
pub struct TableCell {
    /// 格子内容对应的主题在 `nodes` 里的下标；
    /// 矩阵的引导表头、次表头格没有对应主题，为 `None`。
    pub node: Option<usize>,
    pub rect: Rect,
    pub col_span: usize,
    pub row_span: usize,
    pub kind: CellKind,
    /// 格内没有主题时应显示的文字（矩阵的次表头、引导表头）。
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// 标题格（表格的根）。
    Title,
    /// 矩阵主/次表头格、树型表格里带下级节点的格。
    Header,
    /// 矩阵内容格（含空格）、树型表格叶子格、网格子格。
    Content,
}

struct Cell {
    node: Option<usize>,
    kind: CellKind,
    text: Option<String>,
    row: usize,
    col: usize,
    row_span: usize,
    col_span: usize,
    content: (f32, f32),
}

struct SolvedCell {
    cell: Cell,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// docs/format/05 §9.1 的共用表格求解器。
fn solve(cells: Vec<Cell>, lw: f32) -> Vec<SolvedCell> {
    let row_count = cells.iter().map(|c| c.row + c.row_span).max().unwrap_or(0);
    let col_count = cells.iter().map(|c| c.col + c.col_span).max().unwrap_or(0);
    let mut col_w = vec![0.0f32; col_count];
    let mut row_h = vec![0.0f32; row_count];
    for c in &cells {
        if c.col_span == 1 {
            col_w[c.col] = col_w[c.col].max(c.content.0);
        }
        if c.row_span == 1 {
            row_h[c.row] = row_h[c.row].max(c.content.1);
        }
    }
    // 跨列/跨行格不够大时把差额平均加到各列/行。迭代到收敛（宽度互相影响时最多几轮）。
    for _ in 0..64 {
        let mut progressed = false;
        for c in &cells {
            if c.col_span > 1 {
                let span: f32 = col_w[c.col..c.col + c.col_span].iter().sum::<f32>()
                    + lw * (c.col_span - 1) as f32;
                if span + 0.01 < c.content.0 {
                    let extra = (c.content.0 - span) / c.col_span as f32;
                    for w in &mut col_w[c.col..c.col + c.col_span] {
                        *w += extra;
                    }
                    progressed = true;
                }
            }
            if c.row_span > 1 {
                let span: f32 = row_h[c.row..c.row + c.row_span].iter().sum::<f32>()
                    + lw * (c.row_span - 1) as f32;
                if span + 0.01 < c.content.1 {
                    let extra = (c.content.1 - span) / c.row_span as f32;
                    for h in &mut row_h[c.row..c.row + c.row_span] {
                        *h += extra;
                    }
                    progressed = true;
                }
            }
        }
        if !progressed {
            break;
        }
    }
    // 第 c 列的 x = lw×(c+1) + Σ前 c 列宽。
    let mut col_x = Vec::with_capacity(col_count);
    let mut x = 0.0;
    for w in &col_w {
        x += lw;
        col_x.push((x, *w));
        x += w;
    }
    let mut row_y = Vec::with_capacity(row_count);
    let mut y = 0.0;
    for h in &row_h {
        y += lw;
        row_y.push((y, *h));
        y += h;
    }
    cells
        .into_iter()
        .map(|c| {
            let (cx, _) = col_x.get(c.col).copied().unwrap_or((lw, 0.0));
            let (ry, _) = row_y.get(c.row).copied().unwrap_or((lw, 0.0));
            let w: f32 = col_x
                .get(c.col..c.col + c.col_span)
                .unwrap_or(&[])
                .iter()
                .map(|(_, w)| w)
                .sum::<f32>()
                + lw * c.col_span.saturating_sub(1) as f32;
            let h: f32 = row_y
                .get(c.row..c.row + c.row_span)
                .unwrap_or(&[])
                .iter()
                .map(|(_, h)| h)
                .sum::<f32>()
                + lw * c.row_span.saturating_sub(1) as f32;
            SolvedCell {
                cell: c,
                x: cx,
                y: ry,
                w,
                h,
            }
        })
        .collect()
}

/// 矩阵/网格内容部件的内边距（docs §9.3，按根的类别）。
fn pad_of(central: bool, part: CellKind) -> (f32, f32) {
    match (central, part) {
        (true, CellKind::Title) => (35.0, 20.0),
        (true, CellKind::Header) => (24.0, 16.0),
        (false, CellKind::Title) => (24.0, 16.0),
        _ => (8.0, 8.0),
    }
}

/// 孙主题的标签组合：排序去重。`labels` 不是字符串数组时按无标签处理。
fn label_set(doc: &Document, key: TopicKey) -> Vec<String> {
    let mut labels: Vec<String> = doc
        .topic(key)
        .and_then(|t| t.extra.get("labels"))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

// 矩阵扩展的解析用内联闭包完成：serde_json 不在本 crate 的直接依赖里
//（分层白名单限制），通过 mm_model::Extra 里的值经类型推断调用其方法，
// 避免在函数签名里写出具体类型。两个调用点各自内联一遍查找逻辑。

/// 在根主题扩展 org.xmind.ui.spreadsheet 里找 matrixData 的内容对象。
fn matrix_data(doc: &Document, root: TopicKey) -> Option<&mm_model::Extra> {
    let extensions = doc.topic(root)?.extra.get("extensions")?.as_array()?;
    for ext in extensions {
        if ext.get("provider").and_then(|p| p.as_str()) != Some("org.xmind.ui.spreadsheet") {
            continue;
        }
        let entry = ext
            .get("content")?
            .as_array()?
            .iter()
            .find(|e| e.get("name").and_then(|n| n.as_str()) == Some("matrixData"))?;
        return entry.get("content")?.as_object();
    }
    None
}

/// 矩阵登记列：matrixData.secondaryColumns。
fn registered_columns(doc: &Document, root: TopicKey) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let Some(data) = matrix_data(doc, root) else {
        return out;
    };
    if let Some(cols) = data.get("secondaryColumns").and_then(|v| v.as_array()) {
        for col in cols {
            let labels: Vec<String> = col
                .get("labels")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            if !out.contains(&labels) {
                out.push(labels);
            }
        }
    }
    out
}

fn leading_text(doc: &Document, root: TopicKey) -> String {
    let labels: Vec<String> = matrix_data(doc, root)
        .and_then(|d| d.get("leadingColumn"))
        .and_then(|lc| lc.get("labels"))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    if labels.is_empty() {
        " ".to_string()
    } else {
        labels.join(", ")
    }
}

/// 次表头文字尺寸：字号 18（根为中心主题）按字符估算，与 EstimateMeasurer 同口径。
fn measure_header(text: &str) -> (f32, f32) {
    let font = 18.0f32;
    let w: f32 = text
        .chars()
        .map(|c| if (c as u32) >= 0x2E80 { 1.0 } else { 0.56 })
        .sum::<f32>()
        * font;
    (w, font * 1.4)
}

/// 网格列数：根主题扩展 org.xmind.ui.grid 的 grid-number-of-columns，默认 2，范围 1–999。
fn grid_columns(doc: &Document, root: TopicKey) -> usize {
    let mut value = None;
    if let Some(extensions) = doc
        .topic(root)
        .and_then(|t| t.extra.get("extensions"))
        .and_then(|v| v.as_array())
    {
        'found: for ext in extensions {
            if ext.get("provider").and_then(|p| p.as_str()) != Some("org.xmind.ui.grid") {
                continue;
            }
            let Some(entries) = ext.get("content").and_then(|c| c.as_array()) else {
                continue;
            };
            for entry in entries {
                if entry.get("name").and_then(|n| n.as_str()) != Some("grid-number-of-columns") {
                    continue;
                }
                value = entry.get("content").and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                });
                break 'found;
            }
        }
    }
    value
        .map(|n| usize::try_from(n).unwrap_or(2).clamp(1, 999))
        .unwrap_or(2)
}

/// 表格在画布里的排布。`placed` 给出每个「格内主题」的最终矩形（含根）。
/// 输出格线几何；engine 用它改写 nodes 的 rect。
pub(crate) struct TablePlan {
    pub cells: Vec<TableCell>,
    /// nodes 下标 → 最终矩形（锚点坐标系，根锚点为原点）。
    pub rects: Vec<(usize, Rect)>,
}

pub(crate) fn plan(
    doc: &Document,
    tree: &Tree,
    branch: &dyn Fn(usize) -> (f32, f32),
    structure: Structure,
) -> Option<TablePlan> {
    let root_key = tree.nodes.first()?.topic;
    let central = matches!(tree.nodes[0].style.kind, crate::Kind::Central);
    let mut cells: Vec<Cell> = Vec::new();
    let mut stacked: std::collections::BTreeMap<(usize, usize), Vec<usize>> =
        std::collections::BTreeMap::new();
    let lw = match structure {
        Structure::Grid => {
            if tree.children[0].is_empty() {
                0.0
            } else {
                2.0
            }
        }
        Structure::GridBrainstorming => 0.0,
        _ => tree.nodes[0].style.border_width.max(1.0),
    };

    match structure {
        Structure::Matrix | Structure::MatrixColumn => {
            build_matrix(
                &MatrixCtx {
                    doc,
                    root_key,
                    central,
                },
                tree,
                structure == Structure::Matrix,
                branch,
                &mut cells,
                &mut stacked,
            );
        }
        Structure::TreeTable
        | Structure::TreeTableTop
        | Structure::TreeTableRight
        | Structure::TreeTableBottom => {
            let title = match structure {
                Structure::TreeTable => TitleAt::Left,
                Structure::TreeTableTop => TitleAt::Top,
                Structure::TreeTableRight => TitleAt::Right,
                _ => TitleAt::Bottom,
            };
            build_treetable(tree, title, branch, &mut cells);
        }
        Structure::Grid | Structure::GridBrainstorming => {
            let columns = if structure == Structure::GridBrainstorming {
                2
            } else {
                grid_columns(doc, root_key)
            };
            build_grid(tree, columns, branch, &mut cells);
        }
        _ => return None,
    }
    if cells.is_empty() {
        return None;
    }

    let solved = solve(cells, lw.max(1.0));
    // 表格尺寸：lw×(列数+1) + Σ列宽。
    let width = solved.iter().map(|c| c.x + c.w).fold(0.0f32, f32::max) + lw.max(1.0);
    let height = solved.iter().map(|c| c.y + c.h).fold(0.0f32, f32::max) + lw.max(1.0);

    // 标题格里根节点的位置：水平居中、垂直居中（网格为水平居中顶对齐，见 §11.1）。
    let title_cell = solved.iter().find(|c| c.cell.node == Some(0))?;
    let root_size = (tree.nodes[0].rect.w, tree.nodes[0].rect.h);
    let root_in_table = (
        title_cell.x + (title_cell.w - root_size.0) / 2.0,
        title_cell.y
            + if matches!(structure, Structure::Grid | Structure::GridBrainstorming) {
                0.0
            } else {
                (title_cell.h - root_size.1) / 2.0
            },
    );
    // 表格左上角在画布坐标里的位置：根锚点（节点中心）在原点。
    let origin = (
        -(root_in_table.0 + root_size.0 / 2.0),
        -(root_in_table.1 + root_size.1 / 2.0),
    );

    let mut rects = Vec::new();
    let mut out_cells = Vec::new();
    for c in solved {
        let rect = Rect {
            x: origin.0 + c.x,
            y: origin.1 + c.y,
            w: c.w,
            h: c.h,
        };
        out_cells.push(TableCell {
            node: c.cell.node,
            rect,
            col_span: c.cell.col_span,
            row_span: c.cell.row_span,
            kind: c.cell.kind,
            text: c.cell.text.clone(),
        });
        // 格内主题定位：多主题内容格竖直（或横向）堆叠，其余居中。
        if let Some(node) = c.cell.node {
            let key = (c.cell.row, c.cell.col);
            let members = stacked.get(&key);
            let horizontal = structure == Structure::MatrixColumn;
            if let Some(members) = members.filter(|m| m.len() > 1) {
                let (pad, padv) = pad_of(central, CellKind::Content);
                let (_, minor) = crate::spacing(tree.nodes[0].style.kind);
                let mut cursor = if horizontal {
                    rect.x + pad
                } else {
                    rect.y + padv
                };
                for &m in members {
                    let size = branch(m);
                    let node_size = (tree.nodes[m].rect.w, tree.nodes[m].rect.h);
                    // 竖直堆叠间距 26 与 content_size 的测量口径一致；
                    // 水平堆叠（按列矩阵）的分支宽已经含进列宽。
                    let step = 26.0f32.max(minor);
                    let placed_rect = if horizontal {
                        let r = Rect {
                            x: cursor,
                            y: rect.y + (c.h - node_size.1) / 2.0,
                            w: node_size.0,
                            h: node_size.1,
                        };
                        cursor += size.0 + step;
                        r
                    } else {
                        let r = Rect {
                            x: rect.x + pad,
                            y: cursor,
                            w: node_size.0,
                            h: node_size.1,
                        };
                        cursor += node_size.1 + step;
                        r
                    };
                    rects.push((m, placed_rect));
                }
            } else {
                let size = (tree.nodes[node].rect.w, tree.nodes[node].rect.h);
                rects.push((
                    node,
                    Rect {
                        x: rect.x + (c.w - size.0) / 2.0,
                        y: rect.y + (c.h - size.1) / 2.0,
                        w: size.0,
                        h: size.1,
                    },
                ));
            }
        }
    }
    let _ = (width, height);
    Some(TablePlan {
        cells: out_cells,
        rects,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum TitleAt {
    Left,
    Top,
    Right,
    Bottom,
}

/// 解析表格类结构 ID，返回对应的 [`Structure`]。其余结构见 engine::parse。
pub(crate) fn parse(class: &str) -> Option<Structure> {
    let name = class.strip_prefix("org.xmind.ui.")?;
    Some(match name {
        "spreadsheet" => Structure::Matrix,
        "spreadsheet.column" => Structure::MatrixColumn,
        "treetable" => Structure::TreeTable,
        "treetable.toptitle" => Structure::TreeTableTop,
        "treetable.righttitle" => Structure::TreeTableRight,
        "treetable.bottomtitle" => Structure::TreeTableBottom,
        "grid" => Structure::Grid,
        "grid.brainstorming.root" => Structure::GridBrainstorming,
        _ => return None,
    })
}

/// 矩阵的文档上下文：避免 build_matrix 参数过多。
struct MatrixCtx<'a> {
    doc: &'a Document,
    root_key: TopicKey,
    central: bool,
}

fn build_matrix(
    ctx: &MatrixCtx<'_>,
    tree: &Tree,
    by_row: bool,
    branch: &dyn Fn(usize) -> (f32, f32),
    cells: &mut Vec<Cell>,
    stacked: &mut std::collections::BTreeMap<(usize, usize), Vec<usize>>,
) {
    let (doc, root_key, central) = (ctx.doc, ctx.root_key, ctx.central);
    let headers: Vec<usize> = tree.children[0].clone();
    let mut columns: Vec<Vec<String>> = registered_columns(doc, root_key);
    let mut rest: Vec<Vec<String>> = Vec::new();
    for &h in &headers {
        for &g in &tree.children[h] {
            let labels = label_set(doc, tree.nodes[g].topic);
            if !columns.contains(&labels) && !rest.contains(&labels) {
                rest.push(labels);
            }
        }
    }
    // 次表头排序（docs §9.2）：空标签最后；标签个数少的在前；
    // 个数相同逐个比较（短的在前，长度相同按字典序）。
    rest.sort_by(|a, b| {
        a.is_empty()
            .cmp(&b.is_empty())
            .then(a.len().cmp(&b.len()))
            .then_with(|| {
                for (x, y) in a.iter().zip(b.iter()) {
                    let ord = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                std::cmp::Ordering::Equal
            })
    });
    columns.extend(rest);
    if columns.is_empty() {
        columns.push(Vec::new());
    }
    let col_index = |labels: &[String]| {
        columns
            .iter()
            .position(|c| c.as_slice() == labels)
            .unwrap_or(0)
    };

    let (hp, hv) = pad_of(central, CellKind::Header);
    let (cp, cpv) = pad_of(central, CellKind::Content);
    let root_size = (tree.nodes[0].rect.w, tree.nodes[0].rect.h);
    let header_text_cell = |text: String, row: usize, col: usize| {
        let size = measure_header(&text);
        Cell {
            node: None,
            kind: CellKind::Header,
            text: Some(text),
            row,
            col,
            row_span: 1,
            col_span: 1,
            content: (size.0 + hp * 2.0, size.1 + hv * 2.0),
        }
    };
    let column_title = |labels: &[String]| {
        if labels.is_empty() {
            " ".to_string()
        } else {
            labels.join(" ")
        }
    };
    // 内容格尺寸：宽 = 成员分支盒宽最大值 + 左右 pad；高 = Σ成员盒高 + 上下 pad
    // （按列矩阵横向排时宽高互换口径，见文件头简化说明）。
    let content_size = |members: &[usize], horizontal: bool| {
        if members.is_empty() {
            return (cp * 2.0, cpv * 2.0);
        }
        if horizontal {
            let w: f32 = members.iter().map(|&m| branch(m).0).sum::<f32>() + cp * 2.0;
            let h: f32 = members
                .iter()
                .map(|&m| tree.nodes[m].rect.h)
                .fold(0.0, f32::max)
                + cpv * 2.0;
            (w, h)
        } else {
            // 竖直堆叠的间距与格内 logic 列一致（major = 主分支档 26 或孙级 6，
            // 统一取 26 保守值，避免行高不足溢出格子）。
            let gap = 26.0f32;
            let w: f32 = members.iter().map(|&m| branch(m).0).fold(0.0, f32::max) + cp * 2.0;
            let h: f32 = members.iter().map(|&m| tree.nodes[m].rect.h).sum::<f32>()
                + gap * members.len().saturating_sub(1) as f32
                + cpv * 2.0;
            (w, h)
        }
    };

    if by_row {
        cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: 1,
            col_span: columns.len() + 1,
            content: root_size,
        });
        cells.push(header_text_cell(leading_text(doc, root_key), 1, 0));
        for (ci, col) in columns.iter().enumerate() {
            cells.push(header_text_cell(column_title(col), 1, ci + 1));
        }
        for (hi, &h) in headers.iter().enumerate() {
            let row = hi + 2;
            cells.push(Cell {
                node: Some(h),
                kind: CellKind::Header,
                text: None,
                row,
                col: 0,
                row_span: 1,
                col_span: 1,
                content: (tree.nodes[h].rect.w, tree.nodes[h].rect.h),
            });
            let mut per_col: Vec<Vec<usize>> = vec![Vec::new(); columns.len()];
            for &g in &tree.children[h] {
                let labels = label_set(doc, tree.nodes[g].topic);
                per_col[col_index(&labels)].push(g);
            }
            for (ci, members) in per_col.iter().enumerate() {
                let key = (row, ci + 1);
                stacked.insert(key, members.clone());
                cells.push(Cell {
                    node: members.first().copied(),
                    kind: CellKind::Content,
                    text: None,
                    row,
                    col: ci + 1,
                    row_span: 1,
                    col_span: 1,
                    content: content_size(members, false),
                });
            }
        }
    } else {
        cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: 1,
            col_span: headers.len().max(1) + 1,
            content: root_size,
        });
        cells.push(header_text_cell(leading_text(doc, root_key), 1, 0));
        for (hi, &h) in headers.iter().enumerate() {
            cells.push(Cell {
                node: Some(h),
                kind: CellKind::Header,
                text: None,
                row: 1,
                col: hi + 1,
                row_span: 1,
                col_span: 1,
                content: (tree.nodes[h].rect.w, tree.nodes[h].rect.h),
            });
        }
        for (ci, col) in columns.iter().enumerate() {
            let row = ci + 2;
            cells.push(header_text_cell(column_title(col), row, 0));
            for (hi, &h) in headers.iter().enumerate() {
                let members: Vec<usize> = tree.children[h]
                    .iter()
                    .copied()
                    .filter(|&g| label_set(doc, tree.nodes[g].topic) == *col)
                    .collect();
                stacked.insert((row, hi + 1), members.clone());
                cells.push(Cell {
                    node: members.first().copied(),
                    kind: CellKind::Content,
                    text: None,
                    row,
                    col: hi + 1,
                    row_span: 1,
                    col_span: 1,
                    content: content_size(&members, true),
                });
            }
        }
    }
}

fn build_treetable(
    tree: &Tree,
    title: TitleAt,
    branch: &dyn Fn(usize) -> (f32, f32),
    cells: &mut Vec<Cell>,
) {
    // 每个主题一个格，rowSpan = 它子树的行数；叶子占一行。
    let mut row_span = vec![1usize; tree.nodes.len()];
    for i in (1..tree.nodes.len()).rev() {
        if !tree.children[i].is_empty() {
            row_span[i] = tree.children[i].iter().map(|&c| row_span[c]).sum();
        }
    }
    // 行起始：父块起始 + 前面兄弟的行数之和。
    let mut starts = vec![0usize; tree.nodes.len()];
    for index in 1..tree.nodes.len() {
        if let Some(parent) = tree.nodes[index].parent {
            let base = starts[parent];
            let mut offset = 0usize;
            for &sibling in &tree.children[parent] {
                if sibling == index {
                    break;
                }
                offset += row_span[sibling];
            }
            starts[index] = base + offset;
        }
    }
    // 收集表格体主题（根以外、先序）。
    let mut body: Vec<usize> = Vec::new();
    {
        let mut stack: Vec<usize> = tree.children[0].iter().rev().copied().collect();
        while let Some(node) = stack.pop() {
            body.push(node);
            for &c in tree.children[node].iter().rev() {
                stack.push(c);
            }
        }
    }
    let total_rows: usize = tree.children[0]
        .iter()
        .map(|&c| row_span[c])
        .sum::<usize>()
        .max(1);
    let max_depth = body.iter().map(|&b| tree.nodes[b].depth).max().unwrap_or(0);
    // 表格体列数：第 1 级在列 0（体坐标），第 depth 级在列 depth-1。
    let body_cols = max_depth.max(1);
    // 各块列数补齐到最大：加大每行最后一格的 columnSpan。
    let mut last_in_row: std::collections::BTreeMap<usize, usize> =
        std::collections::BTreeMap::new();
    for (bi, &node) in body.iter().enumerate() {
        let row = starts[node];
        last_in_row
            .entry(row)
            .and_modify(|e| {
                if tree.nodes[node].depth >= tree.nodes[body[*e]].depth {
                    *e = bi;
                }
            })
            .or_insert(bi);
    }

    let (dr, dc) = match title {
        TitleAt::Top | TitleAt::Bottom => (1usize, 0usize),
        TitleAt::Left | TitleAt::Right => (0usize, 1usize),
    };
    for (bi, &node) in body.iter().enumerate() {
        let depth = tree.nodes[node].depth;
        let col = depth - 1;
        let row = starts[node];
        let is_last = last_in_row.get(&row) == Some(&bi);
        let col_span = if is_last { body_cols - col } else { 1 };
        cells.push(Cell {
            node: Some(node),
            kind: if tree.children[node].is_empty() {
                CellKind::Content
            } else {
                CellKind::Header
            },
            text: None,
            row: row + dr,
            col: col + dc,
            row_span: row_span[node],
            col_span: col_span.max(1),
            content: branch(node),
        });
    }

    let root_size = branch(0);
    match title {
        TitleAt::Top => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: 1,
            col_span: body_cols,
            content: root_size,
        }),
        TitleAt::Bottom => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: total_rows + 1,
            col: 0,
            row_span: 1,
            col_span: body_cols,
            content: root_size,
        }),
        TitleAt::Left => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: total_rows,
            col_span: 1,
            content: root_size,
        }),
        TitleAt::Right => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: body_cols + dc,
            row_span: total_rows,
            col_span: 1,
            content: root_size,
        }),
    }
}

fn build_grid(
    tree: &Tree,
    columns: usize,
    branch: &dyn Fn(usize) -> (f32, f32),
    cells: &mut Vec<Cell>,
) {
    let kids = tree.children[0].clone();
    let n_cols = columns.max(1).min(kids.len().max(1));
    let root_size = branch(0);
    // 标题格内容 = 根节点外盒左右各扩 22、下扩 16（docs §11.1）。
    cells.push(Cell {
        node: Some(0),
        kind: CellKind::Title,
        text: None,
        row: 0,
        col: 0,
        row_span: 1,
        col_span: n_cols,
        content: (root_size.0 + 44.0, root_size.1 + 16.0),
    });
    // 子格内容 = 子主题分支盒四周外扩 22（左右）和 16（上下）。
    for (i, &c) in kids.iter().enumerate() {
        let size = branch(c);
        cells.push(Cell {
            node: Some(c),
            kind: CellKind::Content,
            text: None,
            row: 1 + i / n_cols,
            col: i % n_cols,
            row_span: 1,
            col_span: 1,
            content: (size.0 + 44.0, size.1 + 32.0),
        });
    }
}
