#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_model::{Document, Sheet, Slot, Topic, TopicKey};
use mm_style::{Color, Kind, LineClass, Shape, resolve};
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
        // 带 colorThemeId 的是新文件：没写的字色按底色自动挑。旧文件走兜底表，另有测试。
        "colorThemeId": "Test-#101820-MULTI_LINE_COLORS",
        "map": { "properties": {
            "svg:fill": "#101820", "multi-line-colors": "#FF0000 #00FF00",
            "color-list": "#000000 #FFFFFF"
        }},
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

/// 旧文件的 theme 很多键没写。原版这时不是全用同一套默认值，而是按类别兜底：
/// 分支主题浅灰底圆角矩形，子主题只有下划线，中心主题的线是曲线。
/// 依据 `corpus/real/embed-viewer-test-1.xmind` 和
/// `xmindparser-zen-attachment-callout.xmind` 里原版画的缩略图。
#[test]
fn keys_missing_from_an_old_theme_fall_back_by_topic_kind() {
    let sparse = json!({
        "map": { "properties": { "svg:fill": "#FFFFFF" } },
        "centralTopic": { "properties": { "svg:fill": "#F6212D", "line-color": "#333333", "line-width": "4" } },
        "mainTopic": { "properties": { "border-line-width": "0", "line-width": "3" } },
        "subTopic": { "properties": { "fo:font-size": "11pt" } },
    });
    let (doc, [root, a, _, a1]) = doc_with(Some(sparse), |_, _| {});
    let styles = resolve(&doc, 0).unwrap();

    let central = styles.topic(root).unwrap();
    assert_eq!(central.line_class, LineClass::Curve);
    assert_eq!(central.text_color, Color::WHITE, "红底上自动用白字");

    let main = styles.topic(a).unwrap();
    assert_eq!(main.shape, Shape::RoundedRect);
    assert_eq!(main.fill, Some(Color::rgb(0xEE, 0xEE, 0xEE)));
    assert_eq!(main.border_color, None);
    assert_eq!(main.text_color, Color::rgb(0x33, 0x33, 0x33));
    assert_eq!(
        main.line_color,
        Color::rgb(0x33, 0x33, 0x33),
        "线色沿用中心主题的"
    );

    let sub = styles.topic(a1).unwrap();
    assert_eq!(sub.shape, Shape::Underline);
    assert_eq!(sub.fill, None);
    assert_eq!(sub.line_width, 3.0, "线宽没写就沿用父主题的");
    assert_eq!(sub.border_color, Some(sub.line_color), "下划线和分支线同色");
}

/// 新文件带 colorThemeId，这时底色没写表示跟随分支线的颜色，而不是去查兜底表。
#[test]
fn a_theme_with_a_color_theme_id_follows_the_branch_color_instead() {
    let modern = json!({
        "colorThemeId": "Rainbow-#FFFFFF-MULTI_LINE_COLORS",
        "map": { "properties": { "svg:fill": "#FFFFFF", "multi-line-colors": "#FF0000 #00FF00" } },
        "mainTopic": { "properties": { "border-line-width": "0" } },
    });
    let (doc, [_, a, b, a1]) = doc_with(Some(modern), |_, _| {});
    let styles = resolve(&doc, 0).unwrap();
    assert_eq!(styles.topic(a).unwrap().fill, Some(Color::rgb(255, 0, 0)));
    assert_eq!(styles.topic(b).unwrap().fill, Some(Color::rgb(0, 255, 0)));
    assert_eq!(styles.topic(a).unwrap().text_color, Color::WHITE);
    assert_eq!(styles.topic(a1).unwrap().shape, Shape::Underline);
}
