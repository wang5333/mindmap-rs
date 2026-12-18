//! 导图结构体系与新建默认风格命令（Module 7）：
//! `theme.defaultForNew`、`structure.treeTable`、`structure.matrix`、`structure.grid`、
//! `structure.mindMap`、`structure.logic`、`structure.brace`、`structure.org`、
//! `structure.tree`、`structure.timeline`

use super::{Args, flag, id_of, sheet, text, topic};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Value, json};

const DEFAULT_FOR_NEW_KEY: &str = "defaultThemeForNew";

fn target_topic(
    session: &Session,
    args: &Args,
) -> Result<(usize, mm_model::TopicKey), CommandError> {
    if let Some(key) = topic(session, args, "topic")? {
        let idx = session
            .doc()
            .sheet_of(key)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档".into()))?;
        return Ok((idx, key));
    }
    let idx = sheet(session, args)?;
    let root = session.doc().sheets()[idx].root;
    Ok((idx, root))
}

fn apply_structure(
    session: &mut Session,
    args: &Args,
    family: &'static str,
    default_variant: &'static str,
    variants: &[(&'static str, &'static str)],
) -> Result<Value, CommandError> {
    let (sheet_idx, key) = target_topic(session, args)?;
    let variant = text(args, "variant").unwrap_or(default_variant);
    let structure_id = variants
        .iter()
        .find(|(name, _)| *name == variant)
        .map(|(_, id)| *id)
        .ok_or_else(|| {
            let names: Vec<&str> = variants.iter().map(|(n, _)| *n).collect();
            CommandError::BadArgs(format!(
                "{family} 不支持变体 {variant}，可用：{}",
                names.join("、")
            ))
        })?;
    let next = Some(structure_id.to_string());
    let changed = session.doc().topic(key).map(|t| &t.structure) != Some(&next);
    if changed {
        session.apply(Op::SetStructure {
            topic: key,
            structure: next,
        })?;
    }
    Ok(json!({
        "sheetIndex": sheet_idx,
        "topic": id_of(session, key),
        "family": family,
        "variant": variant,
        "structure": structure_id,
        "changed": changed,
    }))
}

/// 1. `theme.defaultForNew`：控制新建文档时是否沿用上次的骨架与配色。
pub(super) fn theme_default_for_new(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let mut cfg = session
        .preference(DEFAULT_FOR_NEW_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let current = cfg.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    cfg.insert("enabled".into(), json!(enabled));

    if let Some(sk) = text(args, "skeleton") {
        cfg.insert("skeleton".into(), json!(sk));
    } else if !cfg.contains_key("skeleton")
        && let Some(first) = session.doc().sheets().first()
        && let Some(sk) = first
            .extra
            .get("theme")
            .and_then(|t| t.get("skeletonId"))
            .and_then(Value::as_str)
    {
        cfg.insert("skeleton".into(), json!(sk));
    }

    if let Some(ct) = text(args, "colorTheme") {
        cfg.insert("colorTheme".into(), json!(ct));
    } else if !cfg.contains_key("colorTheme")
        && let Some(first) = session.doc().sheets().first()
        && let Some(ct) = first
            .extra
            .get("theme")
            .and_then(|t| t.get("colorThemeId"))
            .and_then(Value::as_str)
    {
        cfg.insert("colorTheme".into(), json!(ct));
    }

    let val = Value::Object(cfg);
    session.set_preference(DEFAULT_FOR_NEW_KEY, val.clone())?;
    Ok(val)
}

/// 2. `structure.treeTable`：树型表格（标题靠左/标题置顶/标题靠右/标题置底）。
pub(super) fn structure_tree_table(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "treeTable",
        "leftTitle",
        &[
            ("leftTitle", "org.xmind.ui.treetable"),
            ("topTitle", "org.xmind.ui.treetable.toptitle"),
            ("rightTitle", "org.xmind.ui.treetable.righttitle"),
            ("bottomTitle", "org.xmind.ui.treetable.bottomtitle"),
        ],
    )
}

/// 3. `structure.matrix`：矩阵图（行/列）。
pub(super) fn structure_matrix(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "matrix",
        "row",
        &[
            ("row", "org.xmind.ui.spreadsheet"),
            ("column", "org.xmind.ui.spreadsheet.column"),
        ],
    )
}

/// 4. `structure.grid`：网格（标准/头脑风暴）。
pub(super) fn structure_grid(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "grid",
        "standard",
        &[
            ("standard", "org.xmind.ui.grid"),
            ("brainstorming", "org.xmind.ui.grid.brainstorming.root"),
        ],
    )
}

/// 5. `structure.mindMap`：思维导图（顺时针/平衡/逆时针/不平衡/对称不平衡）。
pub(super) fn structure_mind_map(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "mindMap",
        "clockwise",
        &[
            ("balanced", "org.xmind.ui.map"),
            ("clockwise", "org.xmind.ui.map.clockwise"),
            ("anticlockwise", "org.xmind.ui.map.anticlockwise"),
            ("unbalanced", "org.xmind.ui.map.unbalanced"),
            (
                "unbalancedSymmetric",
                "org.xmind.ui.map.unbalanced.symmetric",
            ),
        ],
    )
}

/// 6. `structure.logic`：逻辑图（向右/向左）。
pub(super) fn structure_logic(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "logic",
        "right",
        &[
            ("right", "org.xmind.ui.logic.right"),
            ("left", "org.xmind.ui.logic.left"),
        ],
    )
}

/// 7. `structure.brace`：括号图（向右/向左）。
pub(super) fn structure_brace(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "brace",
        "right",
        &[
            ("right", "org.xmind.ui.brace.right"),
            ("left", "org.xmind.ui.brace.left"),
        ],
    )
}

/// 8. `structure.org`：组织结构图（向下/向上）。
pub(super) fn structure_org(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "org",
        "down",
        &[
            ("down", "org.xmind.ui.org-chart.down"),
            ("up", "org.xmind.ui.org-chart.up"),
        ],
    )
}

/// 9. `structure.tree`：树形图（向右/向左/两侧平衡/分支左对齐/分支右对齐及自下而上变体）。
///
/// 两侧平衡对应原版树形图家族的 timeline.vertical 系列（docs/format/05 §6.5），
/// 分支在主干两侧交替；balancedBtt 为自下而上。
pub(super) fn structure_tree(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "tree",
        "right",
        &[
            ("right", "org.xmind.ui.tree.right"),
            ("left", "org.xmind.ui.tree.left"),
            ("rightBtt", "org.xmind.ui.tree.right.btt"),
            ("leftBtt", "org.xmind.ui.tree.left.btt"),
            ("balanced", "org.xmind.ui.timeline.vertical"),
            ("balancedBtt", "org.xmind.ui.timeline.vertical.btt"),
            ("branchAlignedLeft", "org.xmind.ui.tree.branch-aligned.left"),
            (
                "branchAlignedRight",
                "org.xmind.ui.tree.branch-aligned.right",
            ),
            (
                "branchAlignedLeftBtt",
                "org.xmind.ui.tree.branch-aligned.left.btt",
            ),
            (
                "branchAlignedRightBtt",
                "org.xmind.ui.tree.branch-aligned.right.btt",
            ),
        ],
    )
}

/// 10. `structure.timeline`：时间轴（水平/水平反向/水平离轴/垂直/贯穿等）。
pub(super) fn structure_timeline(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    apply_structure(
        session,
        args,
        "timeline",
        "horizontal",
        &[
            ("horizontal", "org.xmind.ui.timeline.horizontal"),
            ("horizontalRtl", "org.xmind.ui.timeline.horizontal.rtl"),
            ("horizontalUp", "org.xmind.ui.timeline.horizontal.up"),
            ("horizontalDown", "org.xmind.ui.timeline.horizontal.down"),
            ("sidedHorizontal", "org.xmind.ui.timeline.sided.horizontal"),
            (
                "sidedHorizontalRtl",
                "org.xmind.ui.timeline.sided.horizontal.rtl",
            ),
            ("vertical", "org.xmind.ui.timeline.vertical"),
            ("verticalBtt", "org.xmind.ui.timeline.vertical.btt"),
            ("throughVertical", "org.xmind.ui.timeline.through.vertical"),
            (
                "throughVerticalBtt",
                "org.xmind.ui.timeline.through.vertical.btt",
            ),
            (
                "throughSymmetricVertical",
                "org.xmind.ui.timeline.through.symmetric.vertical",
            ),
            (
                "throughSymmetricVerticalBtt",
                "org.xmind.ui.timeline.through.symmetric.vertical.btt",
            ),
        ],
    )
}
