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
            Side::Center => panic!("只有中心主题居中"),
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
    let (doc, _) = build(Some("org.xmind.ui.fishbone.leftHeaded"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_eq!(
        layout.unsupported_structure.as_deref(),
        Some("org.xmind.ui.fishbone.leftHeaded")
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
