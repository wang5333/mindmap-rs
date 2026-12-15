#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_model::{Document, Sheet, Slot, Topic, TopicKey};
use mm_style::{Color, Kind, Shape, resolve};
use serde_json::{Value, json};

/// 中心主题下两个主分支，第一个主分支下一个子主题。
fn doc_with(theme: Option<Value>, patch: impl Fn(&str, &mut Topic)) -> (Document, [TopicKey; 4]) {
    let mut doc = Document::new();
    let mut make = |id: &str| {
        let mut topic = Topic::new(id, Some(id.to_string()));
        patch(id, &mut topic);
        doc.alloc(topic).unwrap()
    };
    let (root, a, b, a1) = (make("root"), make("a"), make("b"), make("a1"));
    doc.link(root, Slot::Attached, a).unwrap();
    doc.link(root, Slot::Attached, b).unwrap();
    doc.link(a, Slot::Attached, a1).unwrap();
    let mut extra = serde_json::Map::new();
    if let Some(theme) = theme {
        extra.insert("theme".into(), theme);
    }
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra,
    })
    .unwrap();
    (doc, [root, a, b, a1])
}

fn theme() -> Value {
    json!({
        "map": { "properties": { "svg:fill": "#101820", "multi-line-colors": "#FF0000 #00FF00" } },
        "centralTopic": { "properties": { "svg:fill": "#FFFFFF", "fo:font-size": "30pt" } },
        "mainTopic": { "properties": {
            "svg:fill": "inherited", "border-line-color": "inherited", "fo:font-size": "18pt",
            "shape-class": "org.xmind.topicShape.ellipserect"
        }},
        "subTopic": { "properties": {
            "svg:fill": "inherited", "line-color": "inherited", "fo:font-size": "14pt",
            "shape-class": "org.xmind.topicShape.underline"
        }},
    })
}

#[test]
fn main_branches_take_colors_in_turn_and_descendants_inherit_them() {
    let (doc, [root, a, b, a1]) = doc_with(Some(theme()), |_, _| {});
    let styles = resolve(&doc, 0).unwrap();
    let (red, green) = (Color::rgb(255, 0, 0), Color::rgb(0, 255, 0));

    assert_eq!(styles.background, Color::rgb(0x10, 0x18, 0x20));
    assert!(!styles.builtin_theme);
    assert_eq!(styles.topic(root).unwrap().kind, Kind::Central);
    assert_eq!(styles.topic(a).unwrap().line_color, red);
    assert_eq!(styles.topic(b).unwrap().line_color, green);
    assert_eq!(
        styles.topic(a1).unwrap().line_color,
        red,
        "子主题沿用所在分支的线色"
    );

    // 主分支的填充和边框跟随线色。
    let main = styles.topic(a).unwrap();
    assert_eq!(main.fill, Some(red));
    assert_eq!(main.border_color, Some(red));
    assert_eq!(main.shape, Shape::Pill);
    assert_eq!(main.font_size, 18.0);
    // 下划线形状没有填充。
    assert_eq!(styles.topic(a1).unwrap().fill, None);
}

#[test]
fn a_topics_own_style_wins_over_the_theme() {
    let (doc, [_, a, b, _]) = doc_with(Some(theme()), |id, topic| {
        if id == "a" {
            topic.extra.insert(
                "style".into(),
                json!({ "id": "x", "properties": {
                    "svg:fill": "#0000FF", "fo:font-size": 40, "fo:font-weight": "bold",
                    "fo:text-decoration": "line-through underline"
                }}),
            );
        }
    });
    let styles = resolve(&doc, 0).unwrap();
    let a = styles.topic(a).unwrap();
    assert_eq!(a.fill, Some(Color::rgb(0, 0, 255)));
    assert_eq!(a.font_size, 40.0, "数字写法的字号也要认");
    assert!(a.bold && a.underline && a.strike);
    // 没改过的主题不受影响。
    assert_eq!(styles.topic(b).unwrap().fill, Some(Color::rgb(0, 255, 0)));
    assert!(!styles.topic(b).unwrap().bold);
}

#[test]
fn text_color_contrasts_with_the_fill_when_not_specified() {
    let (doc, [root, a, _, a1]) = doc_with(Some(theme()), |id, topic| {
        if id == "a" {
            topic.extra.insert(
                "style".into(),
                json!({ "properties": { "svg:fill": "#111111" } }),
            );
        }
    });
    let styles = resolve(&doc, 0).unwrap();
    assert_eq!(
        styles.topic(root).unwrap().text_color,
        Color::BLACK,
        "白底黑字"
    );
    assert_eq!(
        styles.topic(a).unwrap().text_color,
        Color::WHITE,
        "深底白字"
    );
    // 没有填充的主题看的是画布背景，这里背景是深色。
    assert_eq!(styles.topic(a1).unwrap().text_color, Color::WHITE);
}

#[test]
fn a_sheet_without_a_theme_gets_the_builtin_look() {
    let (doc, [root, a, _, a1]) = doc_with(None, |_, _| {});
    let styles = resolve(&doc, 0).unwrap();
    assert!(styles.builtin_theme);
    assert_eq!(styles.len(), 4);
    assert!(styles.topic(root).unwrap().fill.is_some_and(Color::is_dark));
    assert_eq!(styles.topic(a1).unwrap().shape, Shape::Underline);
    assert_ne!(
        styles.topic(a).unwrap().line_color,
        Color::BLACK,
        "默认外观的分支是彩色的"
    );
    assert!(resolve(&doc, 3).is_none());
}

#[test]
fn colors_parse_the_forms_found_in_files() {
    assert_eq!(Color::parse("#ff8800"), Some(Color::rgb(255, 136, 0)));
    assert_eq!(Color::parse("#FF880080").map(|c| c.a), Some(128));
    assert_eq!(Color::parse("#f80"), Some(Color::rgb(255, 136, 0)));
    assert_eq!(Color::parse("none"), None);
    assert_eq!(Color::parse("#gg0000"), None);
    assert_eq!(Color::parse("#é00000"), None, "非 ASCII 不能让解析崩溃");
    assert_eq!(Color::rgb(255, 136, 0).to_hex(), "#FF8800");
}
