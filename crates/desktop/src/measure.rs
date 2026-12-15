//! 用界面的真实字体量字，布局和画面因此用同一套尺寸。

use eframe::egui;
use mm_layout::{Size, TextMeasurer};

pub struct EguiMeasurer<'a> {
    ctx: &'a egui::Context,
}

impl<'a> EguiMeasurer<'a> {
    pub fn new(ctx: &'a egui::Context) -> Self {
        Self { ctx }
    }
}

impl TextMeasurer for EguiMeasurer<'_> {
    fn measure(&self, text: &str, font_size: f32) -> Size {
        let galley = self.ctx.fonts_mut(|fonts| {
            fonts.layout_no_wrap(
                text.to_string(),
                egui::FontId::proportional(font_size),
                egui::Color32::BLACK,
            )
        });
        let size = galley.size();
        Size {
            w: size.x,
            // 空标题也要占一行的高度。
            h: size.y.max(font_size * 1.2),
        }
    }
}
