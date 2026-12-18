#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_layout::{EstimateMeasurer, Metrics, Side, Structure, TextMeasurer, layout_sheet};
use mm_model::{Document, Op, Sheet, Slot, Topic, TopicKey};

fn build(structure: Option<&str>, branches: &[(&str, &[&str])]) -> (Document, TopicKey) {
    let mut doc = Document::new();
    let mut root_topic = Topic::new("root", Some("中心主题".into()));
    root_topic.structure = structure.map(str::to_string);
    let root = doc.alloc(root_topic).unwrap();
    for (name, leaves) in branches {
        let branch = doc.alloc(Topic::new(*name, Some((*name).into()))).unwrap();
        doc.link(root, Slot::Attached, branch).unwrap();
        for leaf in *leaves {
            let key = doc.alloc(Topic::new(*leaf, Some((*leaf).into()))).unwrap();
            doc.link(branch, Slot::Attached, key).unwrap();
        }
    }
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();
    (doc, root)
}

const BRANCHES: &[(&str, &[&str])] = &[
    ("市场调研", &["竞品分析", "用户访谈\n第二行", "定价"]),
    ("开发计划", &[]),
    ("A very long English branch title", &["x", "y"]),
    ("发布", &["预热", "上线"]),
];

fn assert_no_overlap(doc: &Document, layout: &mm_layout::SheetLayout) {
    for (i, a) in layout.nodes.iter().enumerate() {
        for b in &layout.nodes[i + 1..] {
            assert!(
                !a.rect.intersects(&b.rect),
                "{} 和 {} 重叠",
                doc.topic(a.topic).unwrap().id,
                doc.topic(b.topic).unwrap().id
            );
        }
    }
}

#[test]
fn logic_right_places_children_to_the_right_without_overlap() {
    let (doc, _) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::LogicRight);
    assert_eq!(
        format!("structure.{}", layout.structure.name()),
        "structure.logic.right"
    );
    assert_eq!(layout.nodes.len(), doc.live_count());
    assert_no_overlap(&doc, &layout);
    for node in &layout.nodes[1..] {
        let parent = &layout.nodes[node.parent.unwrap()];
        assert!(node.rect.x >= parent.rect.right(), "子主题应在父主题右侧");
        assert_eq!(node.side, Side::Right);
    }
}

#[test]
fn siblings_keep_document_order_from_top_to_bottom() {
    let (doc, root) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    let y_of = |key: TopicKey| layout.nodes.iter().find(|n| n.topic == key).unwrap().rect.y;
    let ys: Vec<f32> = doc
        .topic(root)
        .unwrap()
        .children()
        .iter()
        .map(|&k| y_of(k))
        .collect();
    assert!(
        ys.windows(2).all(|w| w[0] < w[1]),
        "一级分支的上下顺序应与文档一致：{ys:?}"
    );
}

#[test]
fn mind_map_splits_branches_to_both_sides() {
    let (doc, _) = build(None, BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_eq!(
        format!("structure.{}", layout.structure.name()),
        "structure.mindMap"
    );
    assert_no_overlap(&doc, &layout);
    let root = &layout.nodes[0];
    let (mut left, mut right) = (0, 0);
    for node in &layout.nodes[1..] {
        match node.side {
            Side::Left => {
                left += 1;
                assert!(node.rect.right() <= root.rect.x);
            }
            Side::Right => {
                right += 1;
                assert!(node.rect.x >= root.rect.right());
            }
            other => panic!("导图的分支只在左右两侧：{other:?}"),
        }
    }
    assert!(left > 0 && right > 0);
}

#[test]
fn folded_branch_hides_descendants_and_frees_their_space() {
    let (mut doc, _) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let open = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    let branch = doc.find("市场调研").unwrap();
    doc.apply(Op::SetFolded {
        topic: branch,
        folded: true,
    })
    .unwrap();
    let folded = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();

    assert_eq!(folded.nodes.len(), open.nodes.len() - 3);
    assert_eq!(
        folded
            .nodes
            .iter()
            .find(|n| n.topic == branch)
            .unwrap()
            .hidden,
        3
    );
    assert!(
        folded.bounds.h < open.bounds.h,
        "折叠后应收回子树占用的高度"
    );
}

#[test]
fn unknown_structure_falls_back_and_says_so() {
    // ice-cream-pancake 是演示模块的扩展 ID，不是布局结构（docs/format/05 §0.3），
    // 用它当样本保证回退路径长期有效。spreadsheet 已实现，不能再当未知结构的样本。
    let (doc, _) = build(Some("org.xmind.ui.ice-cream-pancake"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_eq!(
        layout.unsupported_structure.as_deref(),
        Some("org.xmind.ui.ice-cream-pancake")
    );
}

#[test]
fn layout_depends_only_on_the_measurer() {
    struct Fixed;
    impl TextMeasurer for Fixed {
        fn measure(&self, _: &str, _: f32) -> mm_layout::Size {
            mm_layout::Size { w: 50.0, h: 20.0 }
        }
    }
    let (doc, _) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let metrics = Metrics::default();
    let layout = layout_sheet(&doc, 0, &Fixed, &metrics).unwrap();
    for node in &layout.nodes {
        assert_eq!(node.rect.w, 50.0 + metrics.pad_x * 2.0);
        assert_eq!(node.rect.h, 20.0 + metrics.pad_y * 2.0);
    }
}

#[test]
fn deep_chain_does_not_overflow_the_stack() {
    let mut doc = Document::new();
    let root = doc.alloc(Topic::new("0", Some("0".into()))).unwrap();
    let mut parent = root;
    for i in 1..50_000 {
        let child = doc
            .alloc(Topic::new(i.to_string(), Some("节点".into())))
            .unwrap();
        doc.link(parent, Slot::Attached, child).unwrap();
        parent = child;
    }
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.nodes.len(), 50_000);
}

fn layout_of(structure: &str) -> (Document, mm_layout::SheetLayout) {
    let (doc, _) = build(Some(structure), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(
        layout.unsupported_structure, None,
        "{structure} 应该已经实现"
    );
    assert_eq!(layout.nodes.len(), doc.live_count());
    assert_no_overlap(&doc, &layout);
    (doc, layout)
}

#[test]
fn every_implemented_structure_is_reachable_from_a_file_name() {
    let names = [
        ("org.xmind.ui.map.clockwise", Structure::MindMap),
        ("org.xmind.ui.map.unbalanced", Structure::MindMapUnbalanced),
        ("org.xmind.ui.logic.right", Structure::LogicRight),
        ("org.xmind.ui.logic.left", Structure::LogicLeft),
        ("org.xmind.ui.brace.right", Structure::BraceRight),
        ("org.xmind.ui.brace.left", Structure::BraceLeft),
        ("org.xmind.ui.org-chart.down", Structure::OrgDown),
        ("org.xmind.ui.org-chart.up", Structure::OrgUp),
        ("org.xmind.ui.tree.right", Structure::TreeRight),
        ("org.xmind.ui.tree.left", Structure::TreeLeft),
        ("org.xmind.ui.tree.right.btt", Structure::TreeRightUp),
        ("org.xmind.ui.tree.left.btt", Structure::TreeLeftUp),
        (
            "org.xmind.ui.tree.branch-aligned.left",
            Structure::TreeAlignedLeft,
        ),
        (
            "org.xmind.ui.tree.branch-aligned.right",
            Structure::TreeAlignedRight,
        ),
        (
            "org.xmind.ui.tree.branch-aligned.left.btt",
            Structure::TreeAlignedLeftUp,
        ),
        (
            "org.xmind.ui.tree.branch-aligned.right.btt",
            Structure::TreeAlignedRightUp,
        ),
        (
            "org.xmind.ui.timeline.vertical",
            Structure::TimelineVertical,
        ),
        (
            "org.xmind.ui.timeline.vertical.btt",
            Structure::TimelineVerticalUp,
        ),
        (
            "org.xmind.ui.timeline.horizontal",
            Structure::TimelineHorizontal,
        ),
        (
            "org.xmind.ui.timeline.horizontal.rtl",
            Structure::TimelineHorizontalRtl,
        ),
        (
            "org.xmind.ui.timeline.horizontal.up",
            Structure::TimelineHorizontalUp,
        ),
        (
            "org.xmind.ui.timeline.horizontal.down",
            Structure::TimelineHorizontalDown,
        ),
        (
            "org.xmind.ui.timeline.through.vertical",
            Structure::TimelineThrough,
        ),
        (
            "org.xmind.ui.timeline.through.vertical.btt",
            Structure::TimelineThroughUp,
        ),
        (
            "org.xmind.ui.timeline.through.symmetric.vertical",
            Structure::TimelineSymmetric,
        ),
        (
            "org.xmind.ui.timeline.through.symmetric.vertical.btt",
            Structure::TimelineSymmetricUp,
        ),
        (
            "org.xmind.ui.timeline.sided.horizontal",
            Structure::TimelineSided,
        ),
        (
            "org.xmind.ui.timeline.sided.horizontal.rtl",
            Structure::TimelineSidedRtl,
        ),
        (
            "org.xmind.ui.fishbone.leftHeaded",
            Structure::FishboneLeftHeaded,
        ),
        (
            "org.xmind.ui.fishbone.rightHeaded",
            Structure::FishboneRightHeaded,
        ),
        ("org.xmind.ui.spreadsheet", Structure::Matrix),
        ("org.xmind.ui.spreadsheet.column", Structure::MatrixColumn),
        ("org.xmind.ui.treetable", Structure::TreeTable),
        ("org.xmind.ui.treetable.toptitle", Structure::TreeTableTop),
        (
            "org.xmind.ui.treetable.righttitle",
            Structure::TreeTableRight,
        ),
        (
            "org.xmind.ui.treetable.bottomtitle",
            Structure::TreeTableBottom,
        ),
        ("org.xmind.ui.grid", Structure::Grid),
        (
            "org.xmind.ui.grid.brainstorming.root",
            Structure::GridBrainstorming,
        ),
    ];
    let mut seen = Vec::new();
    for (class, expected) in names {
        let (_, layout) = layout_of(class);
        assert_eq!(layout.structure, expected, "{class}");
        seen.push(expected);
    }
    for structure in Structure::ALL {
        assert!(
            seen.contains(&structure),
            "{structure:?} 没有对应的文件名称"
        );
    }
}

#[test]
fn logic_left_mirrors_logic_right() {
    let (_, right) = layout_of("org.xmind.ui.logic.right");
    let (_, left) = layout_of("org.xmind.ui.logic.left");
    for (a, b) in right.nodes.iter().zip(&left.nodes) {
        assert!((a.rect.x + b.rect.right()).abs() < 0.01, "左右应当镜像");
        assert_eq!(a.rect.y, b.rect.y);
    }
    assert!(left.nodes[1..].iter().all(|n| n.side == Side::Left));
}

#[test]
fn org_chart_puts_children_in_a_row_below_or_above() {
    for (class, below) in [
        ("org.xmind.ui.org-chart.down", true),
        ("org.xmind.ui.org-chart.up", false),
    ] {
        let (doc, layout) = layout_of(class);
        let root = &layout.nodes[0];
        let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
        assert_eq!(mains.len(), doc.topic(root.topic).unwrap().children().len());
        for pair in mains.windows(2) {
            assert!(pair[0].rect.right() <= pair[1].rect.x, "主分支从左到右排");
        }
        for node in &layout.nodes[1..] {
            let parent = &layout.nodes[node.parent.unwrap()];
            if below {
                assert!(node.rect.y >= parent.rect.bottom());
            } else {
                assert!(node.rect.bottom() <= parent.rect.y);
            }
        }
    }
}

#[test]
fn tree_chart_stacks_children_downwards_with_an_indent() {
    let (_, layout) = layout_of("org.xmind.ui.tree.right");
    let root = &layout.nodes[0];
    let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
    for node in &mains {
        assert!(node.rect.y >= root.rect.bottom(), "子主题在父主题下方");
        assert!(
            node.rect.x > root.rect.x + root.rect.w / 2.0,
            "子主题在主干右侧"
        );
        assert_eq!(node.rect.x, mains[0].rect.x, "子主题靠主干的一边对齐");
    }
    for pair in mains.windows(2) {
        assert!(pair[0].rect.bottom() <= pair[1].rect.y);
    }

    let (_, up) = layout_of("org.xmind.ui.tree.left.btt");
    let root = &up.nodes[0];
    for node in up.nodes.iter().filter(|n| n.depth == 1) {
        assert!(node.rect.bottom() <= root.rect.y, "自下而上时子主题在上方");
        assert!(node.rect.right() < root.rect.x + root.rect.w / 2.0);
    }
}

#[test]
fn vertical_timeline_alternates_sides() {
    let (_, layout) = layout_of("org.xmind.ui.timeline.vertical");
    let sides: Vec<Side> = layout
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .map(|n| n.side)
        .collect();
    assert_eq!(
        sides,
        [Side::Right, Side::Left, Side::Right, Side::Left],
        "第一个在右，之后左右交替"
    );
}

#[test]
fn brace_map_draws_one_brace_per_parent() {
    let (doc, layout) = layout_of("org.xmind.ui.brace.right");
    // 每个有子主题的父主题画上下两段括号，中间的子主题没有自己的线。
    let parents = layout
        .nodes
        .iter()
        .filter(|n| !doc.topic(n.topic).unwrap().children().is_empty())
        .count();
    let halves: usize = layout
        .links
        .iter()
        .map(|link| match &link.shape {
            mm_layout::Connector::Path(segments) => segments
                .iter()
                .filter(|s| matches!(s, mm_layout::Seg::Move(_)))
                .count(),
            other => panic!("括号图的线应该是路径：{other:?}"),
        })
        .sum();
    assert_eq!(halves, parents * 2);
}

#[test]
fn a_branch_can_use_its_own_structure() {
    let (mut doc, _) = build(None, BRANCHES);
    let branch = doc.find("市场调研").unwrap();
    doc.apply(Op::SetStructure {
        topic: branch,
        structure: Some("org.xmind.ui.org-chart.down".into()),
    })
    .unwrap();
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_no_overlap(&doc, &layout);
    let parent = layout.nodes.iter().find(|n| n.topic == branch).unwrap();
    assert_eq!(parent.grow, Side::Down);
    for &child in doc.topic(branch).unwrap().children() {
        let node = layout.nodes.iter().find(|n| n.topic == child).unwrap();
        assert!(node.rect.y >= parent.rect.bottom(), "这一支按组织结构图排");
    }
}

#[test]
fn every_visible_child_is_connected() {
    let (_, layout) = layout_of("org.xmind.ui.tree.right");
    assert_eq!(layout.links.len(), layout.nodes.len() - 1);
    let (_, layout) = layout_of("org.xmind.ui.map");
    assert_eq!(layout.links.len(), layout.nodes.len() - 1);
}

#[test]
fn horizontal_timeline_keeps_topics_on_the_axis_and_hangs_children_above_and_below() {
    let (doc, layout) = layout_of("org.xmind.ui.timeline.horizontal");
    let root = &layout.nodes[0];
    let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
    for pair in mains.windows(2) {
        assert!(
            pair[0].rect.right() < pair[1].rect.x,
            "轴上的主题从左到右排"
        );
    }
    for (i, main) in mains.iter().enumerate() {
        assert_eq!(main.rect.center_y(), root.rect.center_y(), "中心压在轴线上");
        for &child in doc.topic(main.topic).unwrap().children() {
            let node = layout.nodes.iter().find(|n| n.topic == child).unwrap();
            if i % 2 == 0 {
                assert!(node.rect.bottom() <= main.rect.y, "第一个的子主题在上方");
            } else {
                assert!(node.rect.y >= main.rect.bottom());
            }
        }
    }
}

#[test]
fn fishbone_alternates_bones_above_and_below_the_spine() {
    let (doc, layout) = layout_of("org.xmind.ui.fishbone.leftHeaded");
    let spine = layout.nodes[0].rect.center_y();
    let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
    for (i, main) in mains.iter().enumerate() {
        let above = i % 2 == 0;
        assert_eq!(
            main.rect.bottom() <= spine,
            above,
            "大骨上下交替，第一根在上"
        );
        assert!(main.rect.x >= layout.nodes[0].rect.right(), "鱼头在左");
        // 小骨上的主题在大骨主题和脊线之间。
        for &child in doc.topic(main.topic).unwrap().children() {
            let node = layout.nodes.iter().find(|n| n.topic == child).unwrap();
            if above {
                assert!(node.rect.y >= main.rect.bottom() && node.rect.bottom() <= spine);
            } else {
                assert!(node.rect.bottom() <= main.rect.y && node.rect.y >= spine);
            }
        }
    }
    let (_, mirrored) = layout_of("org.xmind.ui.fishbone.rightHeaded");
    for (a, b) in layout.nodes.iter().zip(&mirrored.nodes) {
        assert!(
            (a.rect.x + b.rect.right()).abs() < 0.01,
            "鱼头在右是整体镜像"
        );
    }
}
