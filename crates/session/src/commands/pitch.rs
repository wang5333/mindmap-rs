use super::{Args, CommandError, Session, Slot, Value, json, sheet};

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
