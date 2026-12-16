//! 兜底取值：文件的 theme 里没写某个键时，原版最后回退到的值。
//!
//! 依据 `docs/format/03-样式与主题.md` §5.5.2。这张表按类别区分、固定不变，
//! 和结构无关。它只是为了把别人存的旧文件画对，不是本软件的默认外观
//! （那在 `theme.rs`，是原创的）。表是读原版得出的，只在两份旧样本的缩略图上
//! 核对过分支主题底色、子主题形状和中心连线，其余未经原版确认。

/// 某个类别在兜底表里的值。表里没有的返回 `None`。
pub fn value(class: &str, key: &str) -> Option<&'static str> {
    let row = match class {
        "centralTopic" => CENTRAL,
        "mainTopic" => MAIN,
        "subTopic" => SUB,
        "floatingTopic" => FLOATING,
        "summaryTopic" => SUMMARY,
        "calloutTopic" => CALLOUT,
        "importantTopic" => IMPORTANT,
        "minorTopic" => MINOR,
        "expiredTopic" => EXPIRED,
        "boundary" => BOUNDARY,
        "summary" => SUMMARY_LINE,
        "relationship" => RELATIONSHIP,
        _ => return None,
    };
    row.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

type Row = &'static [(&'static str, &'static str)];

const CENTRAL: Row = &[
    ("shape-class", "org.xmind.topicShape.roundedRect"),
    ("line-class", "org.xmind.branchConnection.curve"),
    ("fo:font-size", "30pt"),
    ("fo:font-weight", "800"),
    ("fo:text-align", "center"),
    ("fo:color", "#FFFFFF"),
    ("svg:fill", "#3949AB"),
    ("line-color", "#141414"),
    ("line-width", "2pt"),
    ("border-line-width", "0pt"),
];
const MAIN: Row = &[
    ("shape-class", "org.xmind.topicShape.roundedRect"),
    ("line-class", "org.xmind.branchConnection.roundedElbow"),
    ("fo:font-size", "18pt"),
    ("fo:font-weight", "500"),
    ("fo:text-align", "left"),
    ("fo:color", "#333333"),
    ("svg:fill", "#EEEEEE"),
];
const SUB: Row = &[
    ("shape-class", "org.xmind.topicShape.underline"),
    ("line-class", "org.xmind.branchConnection.roundedElbow"),
    ("fo:font-size", "14pt"),
    ("fo:font-weight", "400"),
    ("fo:text-align", "left"),
    ("fo:color", "#0A0E16"),
    ("svg:fill", "none"),
];
const FLOATING: Row = &[
    ("shape-class", "org.xmind.topicShape.roundedRect"),
    ("line-class", "org.xmind.branchConnection.roundedElbow"),
    ("fo:font-size", "14pt"),
    ("fo:font-weight", "500"),
    ("fo:text-align", "left"),
    ("fo:color", "#FFFFFF"),
    ("svg:fill", "#00897B"),
];
const SUMMARY: Row = &[
    ("shape-class", "org.xmind.topicShape.roundedRect"),
    ("line-class", "org.xmind.branchConnection.roundedElbow"),
    ("fo:font-size", "14pt"),
    ("fo:font-weight", "400"),
    ("fo:text-align", "left"),
    ("fo:color", "#FFFFFF"),
    ("svg:fill", "#00897B"),
];
const CALLOUT: Row = SUMMARY;
const IMPORTANT: Row = &[
    ("svg:fill", "#E53935"),
    ("fo:font-weight", "bold"),
    ("border-line-width", "0"),
];
const MINOR: Row = &[
    ("svg:fill", "#FB8C00"),
    ("fo:font-weight", "bold"),
    ("border-line-width", "0"),
];
const EXPIRED: Row = &[
    ("fo:text-decoration", "line-through"),
    ("fill-pattern", "none"),
];
const BOUNDARY: Row = &[
    ("shape-class", "org.xmind.boundaryShape.roundedRect"),
    ("svg:fill", "#00897B"),
    ("line-color", "#00897B"),
    ("line-width", "2"),
    ("line-pattern", "dash"),
    ("fo:font-size", "14pt"),
];
const SUMMARY_LINE: Row = &[
    ("shape-class", "org.xmind.summaryShape.round"),
    ("line-width", "2pt"),
    ("line-pattern", "solid"),
    ("line-color", "#00897B"),
];
const RELATIONSHIP: Row = &[
    ("shape-class", "org.xmind.relationshipShape.curved"),
    ("arrow-begin-class", "org.xmind.arrowShape.none"),
    ("arrow-end-class", "org.xmind.arrowShape.triangle"),
    ("line-width", "2"),
    ("line-pattern", "dash"),
    ("line-color", "#00897B"),
    ("fo:font-size", "13pt"),
];
