//! P1 攻坚 W1（布局与结构引擎）行为测试。
//! 覆盖：结构布局 8 项、编号 8 项、主题布局类 7 项。验证真实布局坐标与 SVG 产物。

use super::*;

/// 用引擎同一套量字器排第一张画布。
fn layout(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .expect("画布应能排版")
}

/// 主题在布局里的矩形。标题必须唯一。
fn rect_of(s: &Session, layout: &mm_layout::SheetLayout, title: &str) -> mm_layout::Rect {
    let id = s
        .doc()
        .find(title)
        .unwrap_or_else(|| panic!("找不到主题 {title}"));
    layout
        .nodes
        .iter()
        .find(|n| n.topic == id)
        .unwrap_or_else(|| panic!("主题 {title} 没有参与排版"))
        .rect
}

fn node_of<'a>(
    s: &Session,
    layout: &'a mm_layout::SheetLayout,
    title: &str,
) -> &'a mm_layout::Placed {
    let id = s.doc().find(title).expect("主题应存在");
    layout
        .nodes
        .iter()
        .find(|n| n.topic == id)
        .expect("主题应参与排版")
}

/// 5 个高度明显不同的主分支（孙主题数量递增），用于非对称验证。
fn five_asymmetric_branches(s: &mut Session) -> (String, Vec<String>) {
    let r = root(s, 0);
    let mut branches = Vec::new();
    for (i, t) in ["甲", "乙", "丙", "丁", "戊"].iter().enumerate() {
        let b = add(s, &r, t);
        for j in 0..=i {
            add(s, &b, &format!("{t}孙{j}"));
        }
        branches.push(b);
    }
    (r, branches)
}

/// #337：顺时针与逆时针不能再是同一种排法。
/// 行为规则（按顺时针的平衡分侧做左右绕向翻转推导，未经原版确认，
/// 原版核心对逆时针没有单独分支）：
/// - 分侧后两侧各自镜像：顺时针第一个主分支在右半，逆时针在左半；
/// - 右侧分支顺时针从上往下按文档顺序排（第一个在最上），
///   逆时针从下往上按文档顺序排（第一个在最下）；
/// - 左侧分支恰好相反：逆时针从上往下按文档顺序（第一个在最上）。
///
/// 用 5 个高度不同的非对称分支验证，若两者映射相同这些断言不可能同时成立。
#[test]
fn p1_337_clockwise_and_anticlockwise_are_mirrored() {
    let mut s = Session::blank_seeded(1101);
    let (r, branches) = five_asymmetric_branches(&mut s);

    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.clockwise" }),
    );
    let cw_layout = layout(&s);
    let cw: Vec<mm_layout::Rect> = branches
        .iter()
        .map(|b| rect_of(&s, &cw_layout, b))
        .collect();

    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.anticlockwise" }),
    );
    let acw_layout = layout(&s);
    let acw: Vec<mm_layout::Rect> = branches
        .iter()
        .map(|b| rect_of(&s, &acw_layout, b))
        .collect();

    // 第一个主分支：顺时针在右半，逆时针翻到左半。
    let first_cw = node_of(&s, &cw_layout, &branches[0]);
    let first_acw = node_of(&s, &acw_layout, &branches[0]);
    assert_eq!(first_cw.side, mm_layout::Side::Right);
    assert_eq!(first_acw.side, mm_layout::Side::Left);

    // 同一方向下同一主题的坐标必须不同（绕向不同，两侧内容不同）。
    assert!(
        cw.iter()
            .zip(&acw)
            .any(|(a, b)| (a.y - b.y).abs() > 1.0 || (a.x - b.x).abs() > 1.0),
        "顺逆时针布局坐标必须真实不同"
    );

    // 顺时针：右侧分支从上往下按文档顺序，第一个右侧分支的顶边高于其余右侧分支。
    let right_cw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&s, &cw_layout, &branches[i]).side == mm_layout::Side::Right)
        .collect();
    assert!(
        right_cw.windows(2).all(|w| cw[w[0]].y < cw[w[1]].y),
        "顺时针右侧分支应按文档顺序从上往下排：{right_cw:?}"
    );
    // 逆时针：右侧分支从下往上按文档顺序（第一个在最下）。
    let right_acw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&s, &acw_layout, &branches[i]).side == mm_layout::Side::Right)
        .collect();
    assert!(
        right_acw.windows(2).all(|w| acw[w[0]].y > acw[w[1]].y),
        "逆时针右侧分支应按文档顺序从下往上排：{right_acw:?}"
    );
    // 逆时针左侧从上往下按文档顺序；顺时针左侧从下往上。
    let left_acw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&s, &acw_layout, &branches[i]).side == mm_layout::Side::Left)
        .collect();
    assert!(
        left_acw.windows(2).all(|w| acw[w[0]].y < acw[w[1]].y),
        "逆时针左侧分支应按文档顺序从上往下排：{left_acw:?}"
    );
    let left_cw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&s, &cw_layout, &branches[i]).side == mm_layout::Side::Left)
        .collect();
    assert!(
        left_cw.windows(2).all(|w| cw[w[0]].y > cw[w[1]].y),
        "顺时针左侧分支应按文档顺序从下往上排：{left_cw:?}"
    );

    // 撤销回到顺时针的坐标。
    ok(&mut s, "edit.undo", json!({}));
    let undo_layout = layout(&s);
    let back = rect_of(&s, &undo_layout, &branches[0]);
    assert!(
        (back.x - cw[0].x).abs() < 0.01 && (back.y - cw[0].y).abs() < 0.01,
        "撤销后应回到顺时针布局"
    );
}

/// #337：切换顺逆时针后导出的 SVG 文件内容必须真实不同。
#[test]
fn p1_337_svg_differs_between_clockwise_and_anticlockwise() {
    let mut s = Session::blank_seeded(1102);
    let (r, _) = five_asymmetric_branches(&mut s);
    let dir = TempDir::new("p1-337");
    let cw_path = dir.path("cw.svg");
    let acw_path = dir.path("acw.svg");

    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.clockwise" }),
    );
    ok(&mut s, "file.export.svg", json!({ "path": cw_path }));
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.anticlockwise" }),
    );
    ok(&mut s, "file.export.svg", json!({ "path": acw_path }));

    let cw_svg = std::fs::read_to_string(&cw_path).unwrap();
    let acw_svg = std::fs::read_to_string(&acw_path).unwrap();
    assert_ne!(cw_svg, acw_svg, "顺时针与逆时针的 SVG 产物必须不同");
}

/// #347：不平衡导图右侧主分支数立即驱动布局，可调到 0 和全右，撤销还原。
#[test]
fn p1_347_right_count_drives_layout_immediately() {
    let mut s = Session::blank_seeded(1103);
    let (_r, branches) = five_asymmetric_branches(&mut s);

    let sides = |s: &Session| -> Vec<mm_layout::Side> {
        let l = layout(s);
        branches.iter().map(|b| node_of(s, &l, b).side).collect()
    };

    // 固定 4 个在右侧：前 4 个分支在右，最后 1 个在左。
    let res = ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({ "count": 4 }),
    );
    assert_eq!(res["count"], 4);
    let now = sides(&s);
    assert_eq!(
        now,
        [
            mm_layout::Side::Right,
            mm_layout::Side::Right,
            mm_layout::Side::Right,
            mm_layout::Side::Right,
            mm_layout::Side::Left
        ],
        "count=4 时前四个分支应在右侧"
    );

    // 调到 1：只有第一个分支在右。
    ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({ "count": 1 }),
    );
    let now = sides(&s);
    assert_eq!(
        now.iter()
            .filter(|side| **side == mm_layout::Side::Right)
            .count(),
        1,
        "count=1 时右侧应只有一个分支"
    );

    // 调到 0：全部在左。
    ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({ "count": 0 }),
    );
    assert!(
        sides(&s).iter().all(|side| *side == mm_layout::Side::Left),
        "count=0 时全部分支应在左侧"
    );

    // 撤销一步：count=0 的事务回滚，回到 count=1 的布局。
    ok(&mut s, "edit.undo", json!({}));
    let now = sides(&s);
    assert_eq!(
        now.iter()
            .filter(|side| **side == mm_layout::Side::Right)
            .count(),
        1,
        "撤销后右侧应恢复为一个分支"
    );
    // 再撤销一步回到 count=4。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        sides(&s)
            .iter()
            .filter(|side| **side == mm_layout::Side::Right)
            .count(),
        4,
        "撤销两步后右侧应恢复为四个分支"
    );

    // 只读文档拒绝调整。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "structure.unbalancedRightCount",
            json!({ "count": 2 })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}
