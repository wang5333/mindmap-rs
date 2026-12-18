use super::{App, egui, json};

impl App {
    /// 渲染演说窗口
    pub(super) fn pitch_window(&mut self, ctx: &egui::Context) {
        let pitch = match self.session.view().pitch {
            Some(ref p) => p,
            None => return,
        };

        let full_screen = pitch.full_screen;
        let total = pitch.slides.len();
        let index = pitch.index;
        let slide = &pitch.slides[index];
        let parent_title: Option<String> = slide
            .parent
            .and_then(|pi| pitch.slides.get(pi).map(|s| s.title.clone()));

        let builder = egui::ViewportBuilder::default()
            .with_title("演说")
            .with_inner_size([960.0, 540.0])
            .with_fullscreen(full_screen);

        let end = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("pitch"),
            builder,
            |ui, class| {
                let mut end = class != egui::ViewportClass::EmbeddedWindow
                    && ui.input(|i| i.viewport().close_requested());
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(egui::Color32::from_rgb(20, 20, 40)))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            // 页码（高对比度）
                            ui.label(
                                egui::RichText::new(format!("{}/{}", index + 1, total))
                                    .color(egui::Color32::YELLOW)
                                    .size(18.0),
                            );

                            // 父主题
                            if let Some(ref pt) = parent_title {
                                ui.label(
                                    egui::RichText::new(format!("父主题：{}", pt))
                                        .color(egui::Color32::GRAY)
                                        .size(14.0),
                                );
                            }

                            ui.add_space(40.0);

                            // 可滚动居中白色大标题
                            egui::ScrollArea::vertical()
                                .max_height(360.0)
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            egui::RichText::new(&slide.title)
                                                .color(egui::Color32::WHITE)
                                                .size(48.0),
                                        );
                                    });
                                });

                            ui.add_space(40.0);

                            end |= ui.button("退出演说").clicked();
                        });
                    });
                end
            },
        );
        if end {
            self.run("pitch.present", json!({"enabled":false}));
        }
    }
}
