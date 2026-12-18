use super::{
    Args, CommandError, Session, Slot, Value, flag, json, pdf, required_topic, sheet, text,
};
use std::collections::{BTreeMap, BTreeSet};

/// 演说模式的视图选项，独立于文档和撤销栈。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PitchOptions {
    pub theme: &'static str,
    pub aspect_ratio: &'static str,
    pub delivery: &'static str,
    pub default_image_position: &'static str,
    pub image_positions: BTreeMap<String, &'static str>,
    pub default_list_slide: &'static str,
    pub list_slides: BTreeMap<String, &'static str>,
    pub default_layout: &'static str,
    pub layouts: BTreeMap<String, &'static str>,
    pub hidden_topics: BTreeSet<String>,
    pub summary_slide: bool,
    pub branding: bool,
    pub branding_text: Option<String>,
}

impl Default for PitchOptions {
    fn default() -> Self {
        Self {
            theme: "auto",
            aspect_ratio: "16:9",
            delivery: "allAtOnce",
            default_image_position: "auto",
            image_positions: BTreeMap::new(),
            default_list_slide: "bullet",
            list_slides: BTreeMap::new(),
            default_layout: "auto",
            layouts: BTreeMap::new(),
            hidden_topics: BTreeSet::new(),
            summary_slide: false,
            branding: true,
            branding_text: None,
        }
    }
}

/// 单张幻灯片
pub struct Slide {
    pub id: String,
    pub title: String,
    pub depth: usize,
    pub parent: Option<usize>,
}

/// 演说模式状态
pub struct Pitch {
    pub slides: Vec<Slide>,
    pub index: usize,
    pub animation: bool,
    pub shortcuts: bool,
    pub full_screen: bool,
    pub sheet: usize,
}

impl Pitch {
    /// 返回当前演说状态
    pub(super) fn status(&self) -> Value {
        let slide = &self.slides[self.index];
        json!({
            "index": self.index,
            "total": self.slides.len(),
            "topic": slide.id,
            "title": slide.title,
            "fullScreen": self.full_screen,
            "sheetIndex": self.sheet,
        })
    }

    /// 启动演说模式
    pub(super) fn start(
        s: &mut Session,
        args: &Args,
        full_screen: bool,
    ) -> Result<Value, CommandError> {
        let page: usize = sheet(s, args)?;

        // 专注模式或已在演说中时拒绝
        if s.view.zen.is_some() || s.view.pitch.is_some() {
            return Err(CommandError::BadArgs(
                "专注模式或演说模式已激活".to_string(),
            ));
        }

        // 取根键（Copy 类型）
        let root_key = s.doc().sheets()[page].root;

        // 显式栈先序遍历，收集只读标题快照
        let mut slides: Vec<Slide> = Vec::new();
        let mut stack = vec![(root_key, 0, None)];

        while let Some((key, depth, parent_idx)) = stack.pop() {
            let topic = match s.doc().topic(key) {
                Some(t) => t,
                None => return Err(CommandError::BadArgs("演说主题不可用".into())),
            };

            if depth > 0 && !matches!(topic.slot(), Slot::Attached) {
                continue;
            }
            if depth > 0 && s.view.pitch_options.hidden_topics.contains(&topic.id) {
                continue;
            }
            let slide = Slide {
                id: topic.id.clone(),
                title: topic.title_str().to_string(),
                depth,
                parent: parent_idx,
            };
            let my_idx = slides.len();
            slides.push(slide);

            // 子节点逆序入栈以保持先序顺序
            let children = topic.children();
            for child_key in children.iter().rev() {
                stack.push((*child_key, depth + 1, Some(my_idx)));
            }
        }

        if s.view.pitch_options.summary_slide && !slides.is_empty() {
            slides.push(Slide {
                id: "__summary__".to_string(),
                title: "总结".to_string(),
                depth: 0,
                parent: Some(0),
            });
        }

        let pitch = Pitch {
            slides,
            index: 0,
            full_screen,
            animation: false,
            shortcuts: false,
            sheet: page,
        };

        let val = pitch.status();
        s.view.pitch = Some(pitch);
        Ok(val)
    }
}

const THEMES: &[&str] = &[
    "auto", "classic", "minimal", "dark", "light", "vibrant", "academic",
];
const ASPECT_RATIOS: &[&str] = &["auto", "16:9", "4:3", "9:16", "1:1"];
const IMAGE_POSITIONS: &[&str] = &["auto", "left", "right", "top", "bottom", "background"];
const LIST_STYLES: &[&str] = &["auto", "bullet", "numbered", "card", "grid", "timeline"];
const DELIVERIES: &[&str] = &["allAtOnce", "byBranch", "byTopic"];
const LAYOUTS: &[&str] = &["auto", "title", "split", "list", "gallery", "focus"];

fn pick_static(
    value: &str,
    choices: &[&'static str],
    what: &str,
) -> Result<&'static str, CommandError> {
    choices
        .iter()
        .copied()
        .find(|&c| c == value)
        .ok_or_else(|| {
            CommandError::BadArgs(format!(
                "{value} 不是有效的{what}，可用：{}",
                choices.join("、")
            ))
        })
}

pub(super) fn theme(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let raw = text(args, "theme").ok_or_else(|| CommandError::BadArgs("缺少 theme 参数".into()))?;
    let matched = pick_static(raw, THEMES, "演说主题")?;
    s.view.pitch_options.theme = matched;
    Ok(json!({ "theme": matched }))
}

pub(super) fn aspect_ratio(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let raw = text(args, "ratio").ok_or_else(|| CommandError::BadArgs("缺少 ratio 参数".into()))?;
    let matched = pick_static(raw, ASPECT_RATIOS, "演说画幅比例")?;
    s.view.pitch_options.aspect_ratio = matched;
    Ok(json!({ "ratio": matched }))
}

pub(super) fn topic_slide(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let node = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if node.parent().is_none() {
        return Err(CommandError::BadArgs(
            "中心主题始终作为演说封面，不能隐藏".into(),
        ));
    }
    let id = node.id.clone();
    let currently_enabled = !s.view.pitch_options.hidden_topics.contains(&id);
    let enabled = flag(args, "enabled").unwrap_or(!currently_enabled);
    if enabled {
        s.view.pitch_options.hidden_topics.remove(&id);
    } else {
        s.view.pitch_options.hidden_topics.insert(id.clone());
    }
    Ok(json!({
        "topic": id,
        "enabled": enabled,
    }))
}

pub(super) fn image_position(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let raw =
        text(args, "position").ok_or_else(|| CommandError::BadArgs("缺少 position 参数".into()))?;
    let matched = pick_static(raw, IMAGE_POSITIONS, "演说图片位置")?;
    if let Some(key) = super::topic(s, args, "topic")? {
        let id = super::id_of(s, key);
        s.view
            .pitch_options
            .image_positions
            .insert(id.clone(), matched);
        Ok(json!({ "topic": id, "position": matched }))
    } else {
        s.view.pitch_options.default_image_position = matched;
        Ok(json!({ "topic": null, "position": matched }))
    }
}

pub(super) fn list_slide(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let raw = text(args, "style").ok_or_else(|| CommandError::BadArgs("缺少 style 参数".into()))?;
    let matched = pick_static(raw, LIST_STYLES, "演说列表样式")?;
    if let Some(key) = super::topic(s, args, "topic")? {
        let id = super::id_of(s, key);
        s.view.pitch_options.list_slides.insert(id.clone(), matched);
        Ok(json!({ "topic": id, "style": matched }))
    } else {
        s.view.pitch_options.default_list_slide = matched;
        Ok(json!({ "topic": null, "style": matched }))
    }
}

pub(super) fn delivery(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let raw = text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
    let matched = pick_static(raw, DELIVERIES, "演说展示节奏")?;
    s.view.pitch_options.delivery = matched;
    Ok(json!({ "mode": matched }))
}

pub(super) fn layout(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let raw =
        text(args, "layout").ok_or_else(|| CommandError::BadArgs("缺少 layout 参数".into()))?;
    let matched = pick_static(raw, LAYOUTS, "演说页面布局")?;
    if let Some(key) = super::topic(s, args, "topic")? {
        let id = super::id_of(s, key);
        s.view.pitch_options.layouts.insert(id.clone(), matched);
        Ok(json!({ "topic": id, "layout": matched }))
    } else {
        s.view.pitch_options.default_layout = matched;
        Ok(json!({ "topic": null, "layout": matched }))
    }
}

pub(super) fn summary_slide(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = flag(args, "enabled").unwrap_or(!s.view.pitch_options.summary_slide);
    s.view.pitch_options.summary_slide = enabled;
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn branding(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = flag(args, "enabled").unwrap_or_else(|| {
        if args.contains_key("text") {
            s.view.pitch_options.branding
        } else {
            !s.view.pitch_options.branding
        }
    });
    s.view.pitch_options.branding = enabled;
    if let Some(raw) = text(args, "text") {
        let trimmed = raw.trim();
        s.view.pitch_options.branding_text = (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    Ok(json!({
        "enabled": s.view.pitch_options.branding,
        "text": s.view.pitch_options.branding_text,
    }))
}

pub(super) fn outline_export_print(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut pdf_args = Args::new();
    if let Some(path) = args.get("path") {
        pdf_args.insert("path".into(), path.clone());
    }
    if let Some(sheet_arg) = args.get("sheet") {
        pdf_args.insert("sheet".into(), sheet_arg.clone());
    }
    if let Some(overwrite) = args.get("overwrite") {
        pdf_args.insert("overwrite".into(), overwrite.clone());
    }
    pdf_args.insert("content".into(), json!("outline"));
    pdf::export_pdf(s, &pdf_args)
}
