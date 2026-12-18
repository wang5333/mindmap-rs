//! 原创程序化矢量素材库：贴纸（13 类 468 个）与插画（12 类 240 个）。
//!
//! 全部为项目原创：每个素材由确定性参数（形状族、调色板、旋转角、配饰组合）实时生成
//! SVG 矢量字节，不复制、不临摹任何原版资源。生成是纯函数：同一 ID 永远得到同一字节，
//! 因此文件包内可以按 xap 资源稳定引用并可逐字节验证往返。

use serde_json::{Value, json};

/// 贴纸类别（13 类，每类 36 个原创矢量贴纸，合计 468）。
pub(crate) const STICKER_CATEGORIES: [(&str, &str, &str, &[&str]); 13] = [
    (
        "animals",
        "动物",
        "animal",
        &[
            "cat",
            "dog",
            "panda",
            "fox",
            "owl",
            "whale",
            "rabbit",
            "tiger",
            "bear",
            "koala",
            "penguin",
            "deer",
            "frog",
            "turtle",
            "bee",
            "butterfly",
            "snail",
            "fish",
            "crab",
            "octopus",
            "seal",
            "duck",
            "chick",
            "horse",
            "sheep",
            "monkey",
            "elephant",
            "lion",
            "giraffe",
            "zebra",
            "squirrel",
            "hedgehog",
            "otter",
            "raccoon",
            "bat",
            "flamingo",
        ],
    ),
    (
        "food",
        "美食",
        "food",
        &[
            "apple", "pear", "peach", "grape", "melon", "lemon", "cherry", "berry", "carrot",
            "corn", "mushroom", "tomato", "bread", "cake", "cookie", "candy", "donut", "icecream",
            "coffee", "tea", "milk", "egg", "cheese", "pizza", "burger", "noodle", "rice", "sushi",
            "dumpling", "shrimp", "honey", "jam", "soup", "salad", "pie", "pudding",
        ],
    ),
    (
        "plants",
        "植物",
        "plant",
        &[
            "leaf",
            "sprout",
            "branch",
            "flower",
            "rose",
            "tulip",
            "sunflower",
            "daisy",
            "lotus",
            "clover",
            "moss",
            "fern",
            "pine",
            "palm",
            "cactus",
            "bamboo",
            "maple",
            "acorn",
            "seed",
            "root",
            "vine",
            "grass",
            "lily",
            "orchid",
            "violet",
            "herb",
            "wheat",
            "cotton",
            "mushroom",
            "ivy",
            "reed",
            "willow",
            "birch",
            "oak",
            "cedar",
            "plum",
        ],
    ),
    (
        "weather",
        "天气",
        "weather",
        &[
            "sun",
            "cloud",
            "rain",
            "snow",
            "storm",
            "wind",
            "fog",
            "rainbow",
            "lightning",
            "hail",
            "drizzle",
            "breeze",
            "frost",
            "dew",
            "sunrise",
            "sunset",
            "moon",
            "star",
            "comet",
            "aurora",
            "tornado",
            "cyclone",
            "drought",
            "humid",
            "chilly",
            "warm",
            "hot",
            "cold",
            "mild",
            "overcast",
            "clear",
            "mist",
            "thunder",
            "shower",
            "sleet",
            "gale",
        ],
    ),
    (
        "transport",
        "交通",
        "transport",
        &[
            "car", "bus", "train", "metro", "tram", "bike", "scooter", "taxi", "truck", "van",
            "ship", "boat", "ferry", "plane", "rocket", "balloon", "glider", "subway", "rail",
            "wagon", "sled", "skate", "board", "canoe", "kayak", "yacht", "cruise", "jeep",
            "lorry", "camel", "carriage", "rickshaw", "trolley", "mono", "copter", "jet",
        ],
    ),
    (
        "sports",
        "运动",
        "sports",
        &[
            "soccer",
            "basketball",
            "tennis",
            "volley",
            "rugby",
            "baseball",
            "golf",
            "hockey",
            "skate",
            "ski",
            "surf",
            "swim",
            "dive",
            "run",
            "sprint",
            "marathon",
            "yoga",
            "box",
            "fencing",
            "archery",
            "rowing",
            "climb",
            "cycle",
            "skipping",
            "darts",
            "bowling",
            "chess",
            "badminton",
            "pingpong",
            "cricket",
            "softball",
            "frisbee",
            "kite",
            "wrestle",
            "judo",
            "karate",
        ],
    ),
    (
        "music",
        "音乐",
        "music",
        &[
            "note", "clef", "piano", "guitar", "violin", "cello", "flute", "drum", "trumpet",
            "sax", "harp", "lyre", "bell", "chime", "mic", "radio", "record", "tape", "disc",
            "tempo", "melody", "rhythm", "chord", "harmony", "opera", "concert", "band", "choir",
            "verse", "chorus", "tune", "song", "beat", "bass", "treble", "echo",
        ],
    ),
    (
        "tools",
        "工具",
        "tools",
        &[
            "hammer", "wrench", "screw", "nail", "saw", "drill", "pliers", "chisel", "ruler",
            "level", "clamp", "vice", "anvil", "forge", "brush", "paint", "pencil", "pen",
            "eraser", "ink", "paper", "clip", "pin", "tape", "glue", "scissors", "knife", "blade",
            "hook", "rope", "chain", "pulley", "gear", "lever", "wheel", "spring",
        ],
    ),
    (
        "celebration",
        "庆祝",
        "celebration",
        &[
            "balloon", "confetti", "ribbon", "gift", "candle", "cake", "firework", "sparkler",
            "flag", "banner", "medal", "trophy", "crown", "star", "heart", "bell", "horn", "drum",
            "mask", "costume", "party", "toast", "cheer", "dance", "parade", "festival",
            "carnival", "lantern", "garland", "wreath", "bouquet", "card", "wish", "luck", "charm",
            "magic",
        ],
    ),
    (
        "emotions",
        "表情",
        "emotion",
        &[
            "happy",
            "joy",
            "smile",
            "laugh",
            "grin",
            "wink",
            "calm",
            "peace",
            "brave",
            "proud",
            "kind",
            "warm",
            "hope",
            "dream",
            "wonder",
            "curious",
            "shy",
            "brave2",
            "sad",
            "tear",
            "worry",
            "angry",
            "frown",
            "grumpy",
            "tired",
            "sleepy",
            "bored",
            "surprised",
            "shock",
            "amazed",
            "love",
            "like",
            "care",
            "trust",
            "brave3",
            "zen",
        ],
    ),
    (
        "learning",
        "学习",
        "learning",
        &[
            "book", "notebook", "pencil", "ruler", "desk", "lamp", "globe", "map", "atlas", "quiz",
            "exam", "grade", "scholar", "tutor", "mentor", "lecture", "seminar", "lab", "flask",
            "beaker", "magnet", "prism", "abacus", "logic", "math", "letter", "word", "phrase",
            "idiom", "proverb", "poem", "essay", "thesis", "degree", "alumni", "campus",
        ],
    ),
    (
        "technology",
        "科技",
        "tech",
        &[
            "chip",
            "circuit",
            "sensor",
            "robot",
            "drone",
            "rocket",
            "radar",
            "laser",
            "screen",
            "keyboard",
            "mouse",
            "server",
            "cloud",
            "data",
            "byte",
            "bit",
            "pixel",
            "code",
            "bug",
            "gear",
            "engine",
            "motor",
            "battery",
            "plug",
            "cable",
            "signal",
            "antenna",
            "satellite",
            "orbit",
            "lens",
            "camera",
            "photo",
            "video",
            "audio",
            "wave",
            "beam",
        ],
    ),
    (
        "travel",
        "旅行",
        "travel",
        &[
            "compass",
            "map",
            "ticket",
            "passport",
            "luggage",
            "backpack",
            "camera",
            "binoculars",
            "tent",
            "campfire",
            "lantern",
            "torch",
            "trail",
            "path",
            "bridge",
            "tunnel",
            "harbor",
            "lighthouse",
            "beacon",
            "buoy",
            "anchor",
            "wheel",
            "helm",
            "sail",
            "mast",
            "deck",
            "cabin",
            "lodge",
            "chalet",
            "inn",
            "hostel",
            "resort",
            "villa",
            "cottage",
            "hut",
            "oasis",
        ],
    ),
];

/// 插画类别（12 类，每类 20 个原创矢量插画，合计 240）。
pub(crate) const ILLUSTRATION_CATEGORIES: [(&str, &str, &[&str]); 12] = [
    (
        "business",
        "商务",
        &[
            "meeting", "deal", "growth", "target", "plan", "budget", "report", "chart", "team",
            "leader", "client", "contract", "startup", "market", "brand", "pitch", "review",
            "office", "career", "network",
        ],
    ),
    (
        "education",
        "教育",
        &[
            "classroom",
            "study",
            "library",
            "science",
            "math",
            "art",
            "music",
            "sport",
            "lab",
            "campus",
            "mentor",
            "homework",
            "exam",
            "diploma",
            "reading",
            "writing",
            "research",
            "quiz",
            "project",
            "lecture",
        ],
    ),
    (
        "technology",
        "科技",
        &[
            "coding", "ai", "cloud", "data", "chip", "robot", "network", "security", "mobile",
            "web", "game", "vr", "startup", "lab", "testing", "deploy", "design", "hardware",
            "software", "quantum",
        ],
    ),
    (
        "nature",
        "自然",
        &[
            "forest",
            "mountain",
            "river",
            "ocean",
            "desert",
            "meadow",
            "valley",
            "island",
            "canyon",
            "glacier",
            "volcano",
            "prairie",
            "wetland",
            "jungle",
            "savanna",
            "tundra",
            "coast",
            "lake",
            "waterfall",
            "geyser",
        ],
    ),
    (
        "life",
        "生活",
        &[
            "home", "family", "cooking", "garden", "pet", "hobby", "shopping", "cleaning",
            "reading", "fitness", "morning", "evening", "weekend", "holiday", "birthday", "picnic",
            "walk", "rest", "tea", "coffee",
        ],
    ),
    (
        "health",
        "健康",
        &[
            "doctor",
            "nurse",
            "clinic",
            "fitness",
            "yoga",
            "running",
            "swimming",
            "nutrition",
            "sleep",
            "mental",
            "therapy",
            "wellness",
            "checkup",
            "vaccine",
            "firstaid",
            "pharmacy",
            "dental",
            "vision",
            "hearing",
            "balance",
        ],
    ),
    (
        "art",
        "艺术",
        &[
            "painting",
            "sculpture",
            "music",
            "dance",
            "theater",
            "cinema",
            "photo",
            "design",
            "craft",
            "poetry",
            "novel",
            "gallery",
            "museum",
            "studio",
            "ceramics",
            "textile",
            "print",
            "collage",
            "sketch",
            "mural",
        ],
    ),
    (
        "science",
        "科学",
        &[
            "physics",
            "chemistry",
            "biology",
            "astronomy",
            "geology",
            "math",
            "ecology",
            "genetics",
            "quantum",
            "space",
            "ocean",
            "climate",
            "energy",
            "material",
            "robotics",
            "neuro",
            "lab",
            "field",
            "theory",
            "experiment",
        ],
    ),
    (
        "travel",
        "旅行",
        &[
            "journey", "voyage", "trek", "cruise", "flight", "roadtrip", "backpack", "camp",
            "beach", "mountain", "city", "village", "island", "heritage", "festival", "market",
            "landmark", "sunset", "aurora", "safari",
        ],
    ),
    (
        "food",
        "美食",
        &[
            "breakfast",
            "lunch",
            "dinner",
            "dessert",
            "bakery",
            "cafe",
            "tea",
            "feast",
            "snack",
            "barbecue",
            "hotpot",
            "seafood",
            "veggie",
            "fruit",
            "spice",
            "soup",
            "noodle",
            "rice",
            "pastry",
            "brunch",
        ],
    ),
    (
        "festival",
        "节庆",
        &[
            "newyear",
            "spring",
            "lantern",
            "dragon",
            "midautumn",
            "harvest",
            "winter",
            "solstice",
            "carnival",
            "parade",
            "firework",
            "reunion",
            "blessing",
            "temple",
            "fair",
            "gala",
            "ceremony",
            "ritual",
            "memorial",
            "jubilee",
        ],
    ),
    (
        "sports",
        "运动",
        &[
            "team",
            "solo",
            "water",
            "snow",
            "indoor",
            "outdoor",
            "strength",
            "endurance",
            "agility",
            "precision",
            "racket",
            "ball",
            "track",
            "field",
            "ring",
            "court",
            "pool",
            "slope",
            "trail",
            "arena",
        ],
    ),
];

const STICKER_PER_CATEGORY: usize = 36;
const ILLUSTRATION_PER_CATEGORY: usize = 20;

/// 调色板（原创配色，每素材按序取 4 色之一作主色）。
const PALETTES: [[&str; 4]; 4] = [
    ["#E8590C", "#F08C00", "#E67700", "#D9480F"], // 暖橙
    ["#1971C2", "#1C7ED6", "#339AF0", "#1864AB"], // 海蓝
    ["#2F9E44", "#40C057", "#37B24D", "#2B8A3E"], // 草绿
    ["#9C36B5", "#AE3EC9", "#862E9C", "#B154CF"], // 堇紫
];

const ACCENTS: [&str; 4] = ["#FFD43B", "#FFE8CC", "#D0EBFF", "#D3F9D8"];

/// 形状族索引（0..8，全部原创几何构图）。
fn shape_family(idx: usize) -> usize {
    idx % 9
}

fn palette(idx: usize) -> &'static [&'static str; 4] {
    &PALETTES[(idx / 9) % PALETTES.len()]
}

fn rotation_deg(idx: usize) -> i32 {
    let table = [0, 15, -12, 24, -20, 8, -6, 30, -15];
    table[idx % table.len()]
}

/// 生成贴纸的原创 SVG（64×64 视窗）。同一 idx+category 永远得到同样字节。
fn sticker_svg(category_index: usize, item_index: usize) -> String {
    let family = shape_family(item_index);
    let pal = palette(item_index);
    let (c1, c2) = (pal[0], pal[1]);
    let accent = ACCENTS[(item_index + category_index) % ACCENTS.len()];
    let rot = rotation_deg(item_index);
    let center = format!(" transform=\"rotate({rot} 32 32)\"");
    // 中心主形状（九族原创构图）
    let body = match family {
        0 => format!("<circle cx=\"32\" cy=\"32\" r=\"20\" fill=\"{c1}\"/>"),
        1 => {
            format!("<rect x=\"12\" y=\"14\" width=\"40\" height=\"36\" rx=\"10\" fill=\"{c1}\"/>")
        }
        2 => format!(
            "<polygon points=\"32,10 38,26 55,26 41,36 46,52 32,43 18,52 23,36 9,26 26,26\" fill=\"{c1}\"/>"
        ),
        3 => format!(
            "<path d=\"M32 52 C10 36 14 14 28 18 C31 19 32 22 32 22 C32 22 33 19 36 18 C50 14 54 36 32 52 Z\" fill=\"{c1}\"/>"
        ),
        4 => format!("<polygon points=\"32,12 52,50 12,50\" fill=\"{c1}\"/>"),
        5 => format!("<polygon points=\"32,10 51,21 51,43 32,54 13,43 13,21\" fill=\"{c1}\"/>"),
        6 => format!(
            "<path d=\"M32 10 C44 24 50 34 50 42 A18 16 0 0 1 14 42 C14 34 20 24 32 10 Z\" fill=\"{c1}\"/>"
        ),
        7 => format!("<path d=\"M44 12 A20 20 0 1 0 44 52 A16 16 0 1 1 44 12 Z\" fill=\"{c1}\"/>"),
        _ => format!("<polygon points=\"32,10 50,32 32,54 14,32\" fill=\"{c1}\"/>"),
    };
    // 高光与点缀（小圆与细节环）
    let hl = format!(
        "<circle cx=\"24\" cy=\"24\" r=\"5\" fill=\"{accent}\" opacity=\"0.85\"/><circle cx=\"42\" cy=\"40\" r=\"3\" fill=\"{c2}\" opacity=\"0.9\"/>"
    );
    // 类别特征环：每类偏移不同，形成可辨识的类别签名
    let ring_r = 24 + (category_index % 4) * 2;
    let ring = format!(
        "<circle cx=\"32\" cy=\"32\" r=\"{ring_r}\" fill=\"none\" stroke=\"{c2}\" stroke-width=\"2\" stroke-dasharray=\"4 3\" opacity=\"0.6\"/>"
    );
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\">{ring}<g{center}>{body}{hl}</g></svg>"
    )
}

/// 生成插画的原创 SVG（160×120 视窗，分层场景构图）。
fn illustration_svg(category_index: usize, item_index: usize) -> String {
    let family = shape_family(item_index);
    let pal = palette(item_index);
    let (c1, c2, c3) = (pal[0], pal[1], pal[2]);
    let accent = ACCENTS[(item_index + category_index) % ACCENTS.len()];
    // 背景层：斜向渐变带（线性渐变原创配色）
    let bg = format!(
        "<defs><linearGradient id=\"bg{category_index}x{item_index}\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop offset=\"0\" stop-color=\"{accent}\"/><stop offset=\"1\" stop-color=\"#FFFFFF\"/></linearGradient></defs><rect width=\"160\" height=\"120\" rx=\"8\" fill=\"url(#bg{category_index}x{item_index})\"/>"
    );
    // 中景地面线
    let horizon_y = 76 + (category_index % 3) * 8;
    let ground = format!(
        "<rect x=\"0\" y=\"{horizon_y}\" width=\"160\" height=\"44\" fill=\"{c3}\" opacity=\"0.35\" rx=\"4\"/>"
    );
    // 主体层：三件套原创组合（大形 + 中形 + 小形）
    let main_shape = match family % 4 {
        0 => format!("<circle cx=\"80\" cy=\"52\" r=\"26\" fill=\"{c1}\"/>"),
        1 => {
            format!("<rect x=\"54\" y=\"28\" width=\"52\" height=\"44\" rx=\"12\" fill=\"{c1}\"/>")
        }
        2 => format!("<polygon points=\"80,24 108,72 52,72\" fill=\"{c1}\"/>"),
        _ => format!(
            "<path d=\"M80 24 C100 44 104 56 104 66 A24 20 0 0 1 56 66 C56 56 60 44 80 24 Z\" fill=\"{c1}\"/>"
        ),
    };
    let mid_shape = match (family + 1) % 3 {
        0 => format!("<circle cx=\"34\" cy=\"44\" r=\"14\" fill=\"{c2}\" opacity=\"0.9\"/>"),
        1 => format!("<polygon points=\"34,30 46,58 22,58\" fill=\"{c2}\" opacity=\"0.9\"/>"),
        _ => format!(
            "<rect x=\"22\" y=\"32\" width=\"24\" height=\"24\" rx=\"8\" fill=\"{c2}\" opacity=\"0.9\"/>"
        ),
    };
    let small_shape = format!(
        "<circle cx=\"126\" cy=\"34\" r=\"8\" fill=\"{c2}\"/><circle cx=\"126\" cy=\"34\" r=\"3.5\" fill=\"{accent}\"/>"
    );
    // 细节层：虚线路径（地平线运动线）
    let detail = format!(
        "<path d=\"M16 96 Q 50 88 84 96 T 152 96\" fill=\"none\" stroke=\"{c1}\" stroke-width=\"3\" stroke-linecap=\"round\" stroke-dasharray=\"1 8\"/>"
    );
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 160 120\">{bg}{ground}{mid_shape}{main_shape}{small_shape}{detail}</svg>"
    )
}

/// 贴纸目录条目。
pub(crate) struct ArtAsset {
    pub id: String,
    pub name: String,
    pub category: &'static str,
    pub category_label: &'static str,
    pub keywords: Vec<String>,
}

fn sticker_catalog() -> Vec<ArtAsset> {
    let mut out = Vec::with_capacity(13 * STICKER_PER_CATEGORY);
    for (ci, (cat, label, en, words)) in STICKER_CATEGORIES.iter().enumerate() {
        for (ii, word) in words.iter().enumerate().take(STICKER_PER_CATEGORY) {
            out.push(ArtAsset {
                id: format!("{cat}-{word}-{ii:02}"),
                name: format!("{label}·{word}{ii:02}"),
                category: cat,
                category_label: label,
                keywords: vec![
                    word.to_string(),
                    en.to_string(),
                    cat.to_string(),
                    label.to_string(),
                ],
            });
        }
        let _ = ci;
    }
    out
}

fn illustration_catalog() -> Vec<ArtAsset> {
    let mut out = Vec::with_capacity(12 * ILLUSTRATION_PER_CATEGORY);
    for (cat, label, words) in ILLUSTRATION_CATEGORIES.iter() {
        for (ii, word) in words.iter().enumerate().take(ILLUSTRATION_PER_CATEGORY) {
            out.push(ArtAsset {
                id: format!("{cat}-{word}-{ii:02}"),
                name: format!("{label}·{word}{ii:02}"),
                category: cat,
                category_label: label,
                keywords: vec![word.to_string(), cat.to_string(), label.to_string()],
            });
        }
    }
    out
}

/// 全量贴纸目录（确定性顺序）。
pub(crate) fn stickers() -> &'static [ArtAsset] {
    static CATALOG: std::sync::LazyLock<Vec<ArtAsset>> = std::sync::LazyLock::new(sticker_catalog);
    &CATALOG
}

/// 全量插画目录。
pub(crate) fn illustrations() -> &'static [ArtAsset] {
    static CATALOG: std::sync::LazyLock<Vec<ArtAsset>> =
        std::sync::LazyLock::new(illustration_catalog);
    &CATALOG
}

fn find<'a>(catalog: &'a [ArtAsset], id: &str) -> Option<(usize, &'a ArtAsset)> {
    catalog.iter().enumerate().find(|(_, a)| a.id == id)
}

/// 按 ID 找贴纸并生成其 SVG 字节。
pub(crate) fn sticker_svg_bytes(id: &str) -> Option<(Vec<u8>, String)> {
    let (idx, asset) = find(stickers(), id)?;
    let cat_idx = STICKER_CATEGORIES
        .iter()
        .position(|(c, _, _, _)| *c == asset.category)
        .unwrap_or(0);
    let item_index = cat_idx * STICKER_PER_CATEGORY + idx % STICKER_PER_CATEGORY;
    Some((
        sticker_svg(cat_idx, item_index).into_bytes(),
        asset.name.clone(),
    ))
}

/// 按 ID 找插画并生成其 SVG 字节。
pub(crate) fn illustration_svg_bytes(id: &str) -> Option<(Vec<u8>, String)> {
    let (idx, asset) = find(illustrations(), id)?;
    let cat_idx = ILLUSTRATION_CATEGORIES
        .iter()
        .position(|(c, _, _)| *c == asset.category)
        .unwrap_or(0);
    let item_index = cat_idx * ILLUSTRATION_PER_CATEGORY + idx % ILLUSTRATION_PER_CATEGORY;
    Some((
        illustration_svg(cat_idx, item_index).into_bytes(),
        asset.name.clone(),
    ))
}

/// 关键词搜索：查询按空白分词，全部词命中（ID/名称/关键词/类别）才算匹配。
pub(crate) fn search<'a>(
    catalog: &'a [ArtAsset],
    query: &str,
    category: Option<&str>,
) -> Vec<&'a ArtAsset> {
    let terms: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    catalog
        .iter()
        .filter(|a| category.is_none_or(|c| a.category == c))
        .filter(|a| {
            terms.iter().all(|term| {
                a.id.contains(term.as_str())
                    || a.name.contains(term.as_str())
                    || a.keywords.iter().any(|k| k.contains(term.as_str()))
                    || a.category_label.contains(term.as_str())
            })
        })
        .collect()
}

pub(crate) fn asset_json(a: &ArtAsset) -> Value {
    json!({
        "id": a.id,
        "name": a.name,
        "category": a.category,
        "categoryLabel": a.category_label,
        "keywords": a.keywords,
    })
}

pub(crate) fn categories_json(kind: &str) -> Value {
    let arr: Vec<Value> = match kind {
        "sticker" => STICKER_CATEGORIES
            .iter()
            .map(|(id, label, _, _)| {
                json!({
                    "id": id,
                    "label": label,
                    "count": STICKER_PER_CATEGORY,
                })
            })
            .collect(),
        _ => ILLUSTRATION_CATEGORIES
            .iter()
            .map(|(id, label, _)| {
                json!({
                    "id": id,
                    "label": label,
                    "count": ILLUSTRATION_PER_CATEGORY,
                })
            })
            .collect(),
    };
    Value::Array(arr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticker_catalog_has_13_categories_and_468_items() {
        assert_eq!(STICKER_CATEGORIES.len(), 13);
        assert_eq!(stickers().len(), 468);
        let mut ids = std::collections::HashSet::new();
        for a in stickers() {
            assert!(ids.insert(a.id.clone()), "贴纸 ID 必须唯一: {}", a.id);
        }
    }

    #[test]
    fn illustration_catalog_has_12_categories() {
        assert_eq!(ILLUSTRATION_CATEGORIES.len(), 12);
        assert_eq!(illustrations().len(), 240);
    }

    #[test]
    fn generation_is_deterministic_and_vector() {
        let (a, _) = sticker_svg_bytes("animals-cat-00").unwrap();
        let (b, _) = sticker_svg_bytes("animals-cat-00").unwrap();
        assert_eq!(a, b, "同一 ID 必须生成同一字节");
        let text = String::from_utf8_lossy(&a);
        assert!(text.starts_with("<svg"));
        assert!(text.contains("viewBox"));
        // 不同 ID 生成不同字节
        let (c, _) = sticker_svg_bytes("animals-dog-01").unwrap();
        assert_ne!(a, c);
    }

    #[test]
    fn search_matches_chinese_and_english_keywords() {
        let hits = search(stickers(), "cat", None);
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|a| a.category == "animals"));
        let zh = search(stickers(), "动物", None);
        assert!(zh.len() >= 30, "中文类别关键词应命中整类");
        let multi = search(stickers(), "动物 cat", None);
        assert!(!multi.is_empty());
        assert!(multi.len() < zh.len(), "多词应收窄结果");
        let none = search(stickers(), "不存在的关键词xyz", None);
        assert!(none.is_empty());
    }
}
