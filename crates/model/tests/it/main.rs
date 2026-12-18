#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_model::{Document, ModelError, Op, Sheet, Slot, Topic, TopicKey};

fn topic(doc: &mut Document, id: &str) -> TopicKey {
    doc.alloc(Topic::new(id, Some(id.to_uppercase()))).unwrap()
}

/// root ─ a ─ a1, a2
///      ─ b
fn sample() -> (Document, [TopicKey; 5]) {
    let mut doc = Document::new();
    let keys = ["root", "a", "a1", "a2", "b"].map(|id| topic(&mut doc, id));
    let [root, a, a1, a2, b] = keys;
    doc.link(root, Slot::Attached, a).unwrap();
    doc.link(a, Slot::Attached, a1).unwrap();
    doc.link(a, Slot::Attached, a2).unwrap();
    doc.link(root, Slot::Attached, b).unwrap();
    let problems = doc
        .push_sheet(Sheet {
            id: "s1".into(),
            title: Some("画布 1".into()),
            root,
            extra: Default::default(),
        })
        .unwrap();
    assert!(problems.is_empty());
    doc.check().unwrap();
    (doc, keys)
}

fn ids(doc: &Document, key: TopicKey) -> Vec<&str> {
    doc.topic(key)
        .unwrap()
        .children()
        .iter()
        .map(|&k| doc.topic(k).unwrap().id.as_str())
        .collect()
}

#[test]
fn move_changes_parent_and_inverse_restores_order() {
    let (mut doc, [root, a, a1, _, b]) = sample();
    let before = doc.clone();

    let inverse = doc
        .apply(Op::Move {
            topic: a1,
            parent: b,
            index: 0,
        })
        .unwrap();
    assert_eq!(ids(&doc, a), ["a2"]);
    assert_eq!(ids(&doc, b), ["a1"]);
    assert_eq!(doc.find("a1"), Some(a1), "移动后 ID 不变");
    doc.check().unwrap();

    doc.apply(inverse).unwrap();
    assert_eq!(ids(&doc, a), ["a1", "a2"]);
    assert_eq!(ids(&doc, root), ["a", "b"]);
    assert!(doc.content_eq(&before));
}

#[test]
fn move_within_same_parent_uses_index_after_removal() {
    let (mut doc, [root, a, _, _, b]) = sample();
    let inverse = doc
        .apply(Op::Move {
            topic: a,
            parent: root,
            index: 1,
        })
        .unwrap();
    assert_eq!(ids(&doc, root), ["b", "a"]);
    assert_eq!(
        doc.apply(Op::Move {
            topic: b,
            parent: root,
            index: 2,
        }),
        Err(ModelError::IndexOutOfRange { index: 2, len: 1 })
    );
    doc.apply(inverse).unwrap();
    assert_eq!(ids(&doc, root), ["a", "b"]);
}

#[test]
fn moving_into_own_subtree_is_refused_and_changes_nothing() {
    let (mut doc, [_, a, a1, _, _]) = sample();
    let before = doc.clone();
    let revision = doc.revision();
    for target in [a, a1] {
        assert_eq!(
            doc.apply(Op::Move {
                topic: a,
                parent: target,
                index: 0,
            }),
            Err(ModelError::WouldCycle)
        );
    }
    assert!(doc.content_eq(&before));
    assert_eq!(doc.revision(), revision);
}

#[test]
fn detached_subtree_is_not_findable_until_reattached() {
    let (mut doc, [_, a, a1, _, _]) = sample();
    let count = doc.live_count();
    let inverse = doc.apply(Op::Detach { topic: a }).unwrap();
    assert_eq!(doc.find("a"), None);
    assert_eq!(doc.find("a1"), None);
    assert_eq!(doc.live_count(), count - 3);
    assert_eq!(
        doc.apply(Op::SetTitle {
            topic: a1,
            title: None,
        }),
        Err(ModelError::NotLive)
    );
    doc.check().unwrap();

    doc.apply(inverse).unwrap();
    assert_eq!(doc.find("a1"), Some(a1));
    assert_eq!(doc.live_count(), count);
    doc.check().unwrap();
}

#[test]
fn root_cannot_be_detached_or_moved() {
    let (mut doc, [root, a, ..]) = sample();
    assert_eq!(
        doc.apply(Op::Detach { topic: root }),
        Err(ModelError::IsRoot)
    );
    assert_eq!(
        doc.apply(Op::Move {
            topic: root,
            parent: a,
            index: 0,
        }),
        Err(ModelError::IsRoot)
    );
}

#[test]
fn order_locked_parent_refuses_structural_edits_but_allows_titles() {
    let mut doc = Document::new();
    let root = topic(&mut doc, "root");
    let mut init = Topic::new("locked", None);
    init.order_locked = true;
    let locked = doc.alloc(init).unwrap();
    let child = topic(&mut doc, "child");
    let other = topic(&mut doc, "other");
    doc.link(root, Slot::Attached, locked).unwrap();
    doc.link(locked, Slot::Attached, child).unwrap();
    doc.link(root, Slot::Attached, other).unwrap();
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();

    let locked_err = Err(ModelError::OrderLocked("locked".into()));
    assert_eq!(doc.apply(Op::Detach { topic: child }), locked_err);
    assert_eq!(
        doc.apply(Op::Move {
            topic: child,
            parent: root,
            index: 0,
        }),
        locked_err
    );
    assert_eq!(
        doc.apply(Op::Move {
            topic: other,
            parent: locked,
            index: 0,
        }),
        locked_err
    );
    doc.apply(Op::SetTitle {
        topic: child,
        title: Some("改标题不受影响".into()),
    })
    .unwrap();
    // 整棵带锁的子树可以一起移动，它内部的顺序没有变。
    doc.apply(Op::Move {
        topic: locked,
        parent: other,
        index: 0,
    })
    .unwrap();
    doc.check().unwrap();
}

#[test]
fn pinned_topic_blocks_removal_of_any_ancestor() {
    let (mut doc, [_, a, a1, _, b]) = sample();
    doc.mark_pinned(a1).unwrap();
    assert_eq!(
        doc.apply(Op::Detach { topic: a }),
        Err(ModelError::Pinned("a1".into()))
    );
    doc.apply(Op::Move {
        topic: a1,
        parent: b,
        index: 0,
    })
    .unwrap();
    doc.apply(Op::Detach { topic: a }).unwrap();
}

#[test]
fn aux_children_keep_their_place_and_cannot_be_moved() {
    let mut doc = Document::new();
    let root = topic(&mut doc, "root");
    let child = topic(&mut doc, "child");
    let floating = topic(&mut doc, "floating");
    doc.link(root, Slot::Attached, child).unwrap();
    doc.link(root, Slot::Aux("detached".into()), floating)
        .unwrap();
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();

    assert_eq!(doc.find("floating"), Some(floating));
    assert_eq!(
        doc.apply(Op::Detach { topic: floating }),
        Err(ModelError::NotAttached)
    );
    doc.apply(Op::SetTitle {
        topic: floating,
        title: Some("可以改名".into()),
    })
    .unwrap();
    doc.check().unwrap();
}

#[test]
fn sheets_insert_and_remove_are_inverse_and_last_sheet_stays() {
    let (mut doc, _) = sample();
    assert_eq!(
        doc.apply(Op::RemoveSheet { index: 0 }),
        Err(ModelError::LastSheet)
    );

    let root = doc.create(Topic::new("r2", Some("第二张".into()))).unwrap();
    let remove = doc
        .apply(Op::InsertSheet {
            index: 1,
            sheet: Box::new(Sheet {
                id: "s2".into(),
                title: Some("画布 2".into()),
                root,
                extra: Default::default(),
            }),
        })
        .unwrap();
    assert_eq!(doc.find("r2"), Some(root));
    assert_eq!(doc.sheet_of(root), Some(1));

    let insert = doc.apply(remove).unwrap();
    assert_eq!(doc.find("r2"), None);
    assert_eq!(doc.sheets().len(), 1);
    doc.apply(insert).unwrap();
    assert_eq!(doc.sheets()[1].id, "s2");
    doc.check().unwrap();
}

#[test]
fn create_refuses_ids_of_deleted_topics() {
    let (mut doc, [_, a, ..]) = sample();
    doc.apply(Op::Detach { topic: a }).unwrap();
    assert_eq!(
        doc.create(Topic::new("a1", None)),
        Err(ModelError::DuplicateId("a1".into())),
        "已删除的主题还能撤销回来，它的 ID 不能被新主题占用"
    );
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// 随机执行一串操作，记录每一步的逆操作；倒序撤销后必须回到初态，再重做必须回到终态。
#[test]
fn random_edits_undo_to_initial_and_redo_to_final() {
    for seed in 1..=20u64 {
        let (mut doc, keys) = sample();
        let initial = doc.clone();
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut all: Vec<TopicKey> = keys.to_vec();
        let mut forward = Vec::new();
        let mut backward = Vec::new();

        for step in 0..300 {
            // 只在还留在文档里的主题上操作，否则大部分步骤都会被拒绝，测不到东西。
            let live: Vec<TopicKey> = all.iter().copied().filter(|&k| doc.is_live(k)).collect();
            let pick = live[rng.below(live.len())];
            let other = live[rng.below(live.len())];
            let slots = doc.topic(other).unwrap().children().len() + 1;
            let op = match rng.below(16) {
                15 => {
                    let fresh = doc
                        .create(Topic::new(format!("m{seed}-{step}"), None))
                        .unwrap();
                    all.push(fresh);
                    let n = doc.topic(other).unwrap().children().len();
                    let (start, end) = if n == 0 {
                        (0, 0)
                    } else {
                        let start = rng.below(n);
                        (start, start + rng.below(n - start))
                    };
                    Op::AttachSummary {
                        topic: fresh,
                        parent: other,
                        entry_id: format!("summary-{seed}-{step}"),
                        start,
                        end,
                    }
                }
                13 => {
                    let t = doc
                        .create(Topic::new(format!("f{seed}-{step}"), None))
                        .unwrap();
                    all.push(t);

                    let root = doc.sheets()[0].root;
                    let aux = doc.topic(root).unwrap().aux();
                    let (group, index) = match aux.iter().position(|g| g.kind == "detached") {
                        Some(gi) => (gi, aux[gi].items.len()),
                        None => (aux.len(), 0),
                    };
                    Op::AttachFloating {
                        topic: t,
                        parent: root,
                        group,
                        index: rng.below(index + 1),
                    }
                }
                14 => Op::DetachFloating { topic: pick },
                11 => {
                    let fresh = doc
                        .create(Topic::new(format!("c{seed}-{step}"), None))
                        .unwrap();
                    all.push(fresh);
                    Op::AttachCallout {
                        topic: fresh,
                        parent: other,
                        group: rng.below(doc.topic(other).unwrap().aux().len() + 1),
                    }
                }
                12 => Op::DetachCallout { topic: pick },
                8 => Op::SetTopicField {
                    topic: pick,
                    key: ["labels", "markers", "notes"][rng.below(3)].to_string(),
                    // 三次里有一次是删除，这样设置、覆盖、删除都会走到。
                    value: (rng.below(3) > 0).then(|| serde_json::json!([format!("值 {step}")])),
                    position: None,
                },
                9 => Op::SetSheetField {
                    sheet: 0,
                    key: ["theme", "style"][rng.below(2)].to_string(),
                    value: (rng.below(3) > 0).then(|| serde_json::json!({ "step": step })),
                    position: None,
                },
                10 => Op::SetStructure {
                    topic: pick,
                    structure: (step % 3 > 0).then(|| format!("org.xmind.ui.s{}", step % 5)),
                },
                0 => Op::SetTitle {
                    topic: pick,
                    title: Some(format!("第 {step} 步")),
                },
                1 => Op::SetFolded {
                    topic: pick,
                    folded: step % 2 == 0,
                },
                2..=4 => Op::Move {
                    topic: pick,
                    parent: other,
                    index: rng.below(slots),
                },
                5 => Op::Detach { topic: pick },
                _ => {
                    let fresh = doc
                        .create(Topic::new(format!("n{seed}-{step}"), None))
                        .unwrap();
                    all.push(fresh);
                    Op::Attach {
                        topic: fresh,
                        parent: other,
                        index: rng.below(slots),
                    }
                }
            };
            if let Ok(inverse) = doc.apply(op.clone()) {
                forward.push(op);
                backward.push(inverse);
            }
            doc.check()
                .unwrap_or_else(|e| panic!("种子 {seed} 第 {step} 步后结构损坏：{e}"));
        }
        assert!(
            forward.len() > 150,
            "种子 {seed} 只成功了 {} 步",
            forward.len()
        );

        let fin = doc.clone();
        for op in backward.iter().rev() {
            doc.apply(op.clone()).unwrap();
        }
        assert!(doc.content_eq(&initial), "种子 {seed} 撤销后没有回到初态");
        for op in &forward {
            doc.apply(op.clone()).unwrap();
        }
        assert!(doc.content_eq(&fin), "种子 {seed} 重做后没有回到终态");
        doc.check().unwrap();
    }
}

#[test]
fn deep_chain_can_be_walked_and_compared() {
    let mut doc = Document::new();
    let root = topic(&mut doc, "0");
    let mut parent = root;
    for i in 1..200_000 {
        let child = doc.alloc(Topic::new(i.to_string(), None)).unwrap();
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
    assert_eq!(doc.walk(root).count(), 200_000);
    assert_eq!(doc.depth(parent), 199_999);
    assert!(doc.content_eq(&doc.clone()));
    doc.check().unwrap();
}

/// 字段删除后撤销，要回到原来的位置：文件里字段的顺序不能因为一次撤销而改变。
#[test]
fn undoing_a_field_removal_restores_its_position() {
    let (mut doc, keys) = sample();
    let topic = keys[1];
    for key in ["markers", "labels", "notes"] {
        doc.apply(Op::SetTopicField {
            topic,
            key: key.into(),
            value: Some(serde_json::json!([key])),
            position: None,
        })
        .unwrap();
    }
    let order = |doc: &Document| -> Vec<String> {
        doc.topic(topic).unwrap().extra.keys().cloned().collect()
    };
    let before = order(&doc);

    let inverse = doc
        .apply(Op::SetTopicField {
            topic,
            key: "labels".into(),
            value: None,
            position: None,
        })
        .unwrap();
    assert!(!order(&doc).contains(&"labels".to_string()));
    doc.apply(inverse).unwrap();
    assert_eq!(order(&doc), before);
}

/// 有专门操作负责的字段，不能绕过它们当普通字段改。
#[test]
fn reserved_fields_cannot_be_set_as_plain_fields() {
    let (mut doc, keys) = sample();
    for key in ["title", "children", "summaries", "boundaries", "id"] {
        let result = doc.apply(Op::SetTopicField {
            topic: keys[1],
            key: key.into(),
            value: Some(serde_json::json!("x")),
            position: None,
        });
        assert_eq!(result, Err(ModelError::ReservedField(key.into())));
    }
    let result = doc.apply(Op::SetSheetField {
        sheet: 0,
        key: "relationships".into(),
        value: None,
        position: None,
    });
    assert_eq!(
        result,
        Err(ModelError::ReservedField("relationships".into()))
    );
}

#[test]
fn restoring_last_floating_keeps_callout_group_and_pinned_topics_safe() {
    let (mut doc, [root, ..]) = sample();

    let f = doc.create(Topic::new("f", None)).unwrap();
    let inv = doc
        .apply(Op::AttachFloating {
            topic: f,
            parent: root,
            group: 0,
            index: 0,
        })
        .unwrap();
    assert!(matches!(inv, Op::DetachFloating { .. }));

    let c = doc.create(Topic::new("c", None)).unwrap();
    let inv2 = doc
        .apply(Op::AttachCallout {
            topic: c,
            parent: root,
            group: 1,
        })
        .unwrap();
    assert!(matches!(inv2, Op::DetachCallout { .. }));

    let before = doc.clone();

    let restore = doc.apply(inv).unwrap();
    doc.apply(restore).unwrap();
    assert!(doc.content_eq(&before));

    assert!(doc.apply(Op::DetachFloating { topic: c }).is_err());

    doc.mark_pinned(f).unwrap();
    assert!(doc.apply(Op::DetachFloating { topic: f }).is_err());
}

#[test]
fn random_relationship_text_edits_are_reversible() {
    let mut doc = Document::new();
    let root = topic(&mut doc, "r");
    let child = topic(&mut doc, "c");
    doc.link(root, Slot::Attached, child).unwrap();
    let mut extra = mm_model::Extra::new();
    extra.insert("relationships".into(),serde_json::json!([{"id":"line","end1Id":"r","end2Id":"c","titleUnedited":true,"unknown":123},{"id":"rich","attributedTitle":[]}]));
    doc.push_sheet(Sheet {
        id: "sheet".into(),
        title: None,
        root,
        extra,
    })
    .unwrap();
    let initial = doc.clone();
    assert!(
        doc.apply(Op::SetRelationshipText {
            sheet: 0,
            id: "rich".into(),
            placeholder: false,
            value: Some("文本".into()),
            position: None
        })
        .is_err()
    );
    let mut rng = Rng(2148);
    let mut backward = Vec::new();
    for i in 0..100 {
        let points = (rng.below(2) == 1).then(|| serde_json::json!({"0":{"x":i,"y":-i}}));
        backward.push(
            doc.apply(Op::SetRelationshipPoints {
                sheet: 0,
                id: "line".into(),
                value: points,
                position: None,
            })
            .unwrap(),
        );
        let placeholder = rng.below(2) == 1;
        let value = (rng.below(3) > 0).then(|| {
            if placeholder {
                serde_json::json!(true)
            } else {
                serde_json::json!(format!("标题{i}"))
            }
        });
        backward.push(
            doc.apply(Op::SetRelationshipText {
                sheet: 0,
                id: "line".into(),
                placeholder,
                value,
                position: None,
            })
            .unwrap(),
        );
    }
    let last = doc.clone();
    let redo: Vec<_> = backward
        .into_iter()
        .rev()
        .map(|op| doc.apply(op).unwrap())
        .collect();
    assert!(doc.content_eq(&initial));
    for op in redo.into_iter().rev() {
        doc.apply(op).unwrap();
    }
    assert!(doc.content_eq(&last));
}

#[test]
fn summary_resize_model_random() {
    let mut doc = Document::new();

    let mut p = Topic::new("p", None);
    p.order_locked = true;
    p.extra.insert(
        "summaries".into(),
        serde_json::json!([{"topicId":"s","range":"(0,2)"}]),
    );
    let root = doc.alloc(p).unwrap();

    let s = topic(&mut doc, "s");
    doc.link(root, Slot::Aux("summary".into()), s).unwrap();
    for id in ["a", "b", "c"] {
        let key = topic(&mut doc, id);
        doc.link(root, Slot::Attached, key).unwrap();
    }
    doc.push_sheet(Sheet {
        id: "sheet".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();

    let initial = doc.clone();
    let mut rng = Rng(452);
    let mut ops = Vec::new();

    for _ in 0..100 {
        let start = rng.below(3);
        let end = start + rng.below(3 - start);
        let op = Op::SetSummaryRange {
            topic: s,
            start,
            end,
        };
        let inverse = doc.apply(op).unwrap();
        ops.push(inverse);
    }

    let snapshot = doc.clone();

    let redo: Vec<_> = ops
        .into_iter()
        .rev()
        .map(|op| doc.apply(op).unwrap())
        .collect();
    assert!(doc.content_eq(&initial));
    for op in redo.into_iter().rev() {
        doc.apply(op).unwrap();
    }
    assert!(doc.content_eq(&snapshot));
}

#[test]
fn boundary_list_and_order_lock_ops_are_reversible() {
    let (mut doc, [root, a, ..]) = sample();
    let initial = doc.clone();
    let one = serde_json::json!([{"id":"b1","range":"(0,1)","rangeStart":0,"rangeEnd":1}]);
    let add = doc
        .apply(Op::SetBoundaryList {
            topic: root,
            value: Some(one.clone()),
        })
        .unwrap();
    assert_eq!(doc.topic(root).unwrap().extra["boundaries"], one);
    let lock = doc
        .apply(Op::SetOrderLocked {
            topic: root,
            locked: true,
        })
        .unwrap();
    assert!(doc.topic(root).unwrap().order_locked);
    assert!(
        doc.apply(Op::Move {
            topic: a,
            parent: root,
            index: 0,
        })
        .is_err()
    );
    doc.apply(lock).unwrap();
    assert!(!doc.topic(root).unwrap().order_locked);
    doc.apply(add).unwrap();
    assert!(doc.content_eq(&initial));
    assert!(doc.topic(root).unwrap().extra.get("boundaries").is_none());
}

#[test]
fn boundary_ops_model_random() {
    let (mut doc, [root, ..]) = sample();
    let initial = doc.clone();
    let mut rng = Rng(731);
    let mut backward = Vec::new();
    for i in 0..100 {
        let current: Vec<serde_json::Value> = doc
            .topic(root)
            .unwrap()
            .extra
            .get("boundaries")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut next = current;
        match rng.below(3) {
            0 => next.push(serde_json::json!({"id": format!("b{i}")})),
            1 if !next.is_empty() => {
                let at = rng.below(next.len());
                next.remove(at);
            }
            _ if !next.is_empty() => {
                let at = rng.below(next.len());
                next[at] = serde_json::json!({"id": format!("c{i}")});
            }
            _ => {}
        }
        let value = if next.is_empty() {
            None
        } else {
            Some(serde_json::Value::Array(next))
        };
        backward.push(
            doc.apply(Op::SetBoundaryList { topic: root, value })
                .unwrap(),
        );
        let count = doc
            .topic(root)
            .unwrap()
            .extra
            .get("boundaries")
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len);
        if count > 0 && rng.below(2) == 0 {
            let at = rng.below(count);
            let value = (rng.below(3) > 0).then(|| serde_json::json!(format!("标题{i}")));
            backward.push(
                doc.apply(Op::SetBoundaryField {
                    topic: root,
                    index: at,
                    key: "title".into(),
                    value,
                    position: None,
                })
                .unwrap(),
            );
        }
        let locked = rng.below(2) == 0;
        backward.push(
            doc.apply(Op::SetOrderLocked {
                topic: root,
                locked,
            })
            .unwrap(),
        );
    }
    let last = doc.clone();
    let redo: Vec<_> = backward
        .into_iter()
        .rev()
        .map(|op| doc.apply(op).unwrap())
        .collect();
    assert!(doc.content_eq(&initial));
    assert_eq!(
        doc.topic(root).unwrap().order_locked,
        initial.topic(root).unwrap().order_locked
    );
    for op in redo.into_iter().rev() {
        doc.apply(op).unwrap();
    }
    assert!(doc.content_eq(&last));
    assert_eq!(
        doc.topic(root).unwrap().order_locked,
        last.topic(root).unwrap().order_locked
    );
}

#[test]
fn relationship_list_and_pin_ops_model_random() {
    let (mut doc, [root, a, a1, a2, b]) = sample();
    let initial = doc.clone();
    let all = [root, a, a1, a2, b];
    let mut rng = Rng(887);
    let mut backward = Vec::new();
    for i in 0..100 {
        let current: Vec<serde_json::Value> = doc.sheets()[0]
            .extra
            .get("relationships")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut next = current;
        match rng.below(3) {
            0 => {
                next.push(serde_json::json!({"id": format!("r{i}"), "end1Id": "a", "end2Id": "b"}))
            }
            1 if !next.is_empty() => {
                let at = rng.below(next.len());
                next.remove(at);
            }
            _ if !next.is_empty() => {
                let at = rng.below(next.len());
                next[at] = serde_json::json!({"id": format!("s{i}")});
            }
            _ => {}
        }
        let value = if next.is_empty() {
            None
        } else {
            Some(serde_json::Value::Array(next))
        };
        backward.push(
            doc.apply(Op::SetRelationshipList { sheet: 0, value })
                .unwrap(),
        );
        let who = all[rng.below(all.len())];
        let pinned = rng.below(2) == 0;
        backward.push(doc.apply(Op::SetPinned { topic: who, pinned }).unwrap());
    }
    let last = doc.clone();
    let redo: Vec<_> = backward
        .into_iter()
        .rev()
        .map(|op| doc.apply(op).unwrap())
        .collect();
    assert!(doc.content_eq(&initial));
    for key in all {
        assert_eq!(
            doc.topic(key).unwrap().pinned,
            initial.topic(key).unwrap().pinned
        );
    }
    for op in redo.into_iter().rev() {
        doc.apply(op).unwrap();
    }
    assert!(doc.content_eq(&last));
    for key in all {
        assert_eq!(
            doc.topic(key).unwrap().pinned,
            last.topic(key).unwrap().pinned
        );
    }
}
