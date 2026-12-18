use super::{App, egui, json};

fn pitch_key(ctx: &egui::Context) -> Option<&'static str> {
    ctx.input_mut(|i| {
        let mut action = None;
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } = event
            else {
                return true;
            };
            if modifiers.alt || modifiers.command || modifiers.ctrl || modifiers.mac_cmd {
                return true;
            }
            let command = match (*key, modifiers.shift) {
                (egui::Key::Space | egui::Key::ArrowRight | egui::Key::ArrowDown, false) => {
                    Some("pitch.next")
                }
                (egui::Key::ArrowLeft | egui::Key::ArrowUp, false) => Some("pitch.prev"),
                (egui::Key::Escape | egui::Key::Q, false) => Some("pitch.exit"),
                (egui::Key::Questionmark, _) | (egui::Key::Slash, true) => {
                    Some("pitch.showShortcuts")
                }
                (egui::Key::ArrowRight, true) => Some("pitch.skipBranch"),
                (egui::Key::ArrowLeft, true) => Some("pitch.backParent"),
                _ => None,
            };
            action = action.or(command);
            command.is_none()
        });
        action
    })
}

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
            .with_min_inner_size([400.0, 260.0])
            .with_fullscreen(full_screen);

        let action = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("pitch"),
            builder,
            |ui, class| {
                let mut action = pitch_key(ui.ctx());
                let mut end = class != egui::ViewportClass::EmbeddedWindow
                    && ui.input(|i| i.viewport().close_requested());
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(egui::Color32::from_rgb(20, 20, 40)))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("下一步").clicked() {
                                    action = Some("pitch.next");
                                }
                                if ui.button("上一步").clicked() {
                                    action = Some("pitch.prev");
                                }
                                if ui.button("快捷键").clicked() {
                                    action = Some("pitch.showShortcuts");
                                }
                                if ui.button("跳过分支").clicked() {
                                    action = Some("pitch.skipBranch");
                                }
                                if ui.button("返回上级").clicked() {
                                    action = Some("pitch.backParent");
                                }
                                end |= ui.button("退出演说").clicked();
                            });
                            // 页码（高对比度）
                            ui.label(
                                egui::RichText::new(format!("{}/{}", index + 1, total))
                                    .color(egui::Color32::YELLOW)
                                    .size(18.0),
                            );

                            egui::ScrollArea::vertical()
                                .id_salt((index, pitch.shortcuts))
                                .show(ui, |ui| {
                                    if pitch.shortcuts {
                                        for (key, desc) in mm_session::commands::pitch_keys() {
                                            ui.label(
                                                egui::RichText::new(format!("{key}  {desc}"))
                                                    .color(egui::Color32::WHITE),
                                            );
                                        }
                                    }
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

                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            egui::RichText::new(&slide.title)
                                                .color(egui::Color32::WHITE)
                                                .size(48.0),
                                        );
                                    });
                                });
                        });
                    });
                if end { Some("pitch.exit") } else { action }
            },
        );
        if let Some(cmd) = action {
            self.run(cmd, json!({}));
            ctx.request_repaint();
        }
    }
}
