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
                (egui::Key::A, false) => Some("pitch.toggleAnimation"),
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
                                if ui.selectable_label(pitch.animation, "动效").clicked() {
                                    action = Some("pitch.toggleAnimation");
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
                                    fade(ui, index, pitch.animation);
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

// 只在切换页时淡入，当前页开关动效始终保持可见。
fn fade_frame(
    prev: Option<(usize, f64)>,
    index: usize,
    enabled: bool,
    now: f64,
) -> ((usize, f64), f32) {
    match prev {
        None => ((index, f64::NEG_INFINITY), 1.0),
        Some((prev_index, prev_start)) => {
            if !enabled {
                ((index, f64::NEG_INFINITY), 1.0)
            } else {
                let start = if index != prev_index { now } else { prev_start };
                let opacity = ((now - start) / 0.18).clamp(0.0, 1.0) as f32;
                ((index, start), opacity)
            }
        }
    }
}

fn fade(ui: &mut egui::Ui, index: usize, enabled: bool) {
    let now = ui.input(|i| i.time);
    let key = egui::Id::unique("pitch-fade");
    let prev = ui.data_mut(|d| d.get_temp::<(usize, f64)>(key));
    let (state, opacity) = fade_frame(prev, index, enabled, now);
    ui.data_mut(|d| d.insert_temp(key, state));
    ui.multiply_opacity(opacity);
    if opacity < 1.0 {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::fade_frame;
    #[test]
    fn first_frame_is_visible() {
        let ((idx, start), opacity) = fade_frame(None, 0, true, 1.0);
        assert_eq!(idx, 0);
        assert!(start.is_infinite() && start < 0.0);
        assert!((opacity - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn page_change_starts_fade() {
        let prev = Some((0, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 5.0);
        assert_eq!(idx, 1);
        assert!((start - 5.0).abs() < f64::EPSILON);
        assert!(opacity.abs() < f32::EPSILON);
    }

    #[test]
    fn halfway_opacity() {
        let prev = Some((1, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 0.09);
        assert_eq!(idx, 1);
        assert!((start - 0.0).abs() < f64::EPSILON);
        assert!((opacity - 0.5).abs() < 0.01);
    }

    #[test]
    fn finished_opacity() {
        let prev = Some((1, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 0.18);
        assert_eq!(idx, 1);
        assert!((start - 0.0).abs() < f64::EPSILON);
        assert!((opacity - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn disable_during_fade() {
        // 先开启并换页，产生 prev
        let prev = Some((1, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 0.05);
        assert_eq!(idx, 1);
        assert!(opacity > 0.0 && opacity < 1.0);

        // 关闭动效：返回完全可见，不闪
        let ((idx2, start2), opacity2) = fade_frame(Some((1, start)), 1, false, 0.06);
        assert_eq!(idx2, 1);
        assert!(start2.is_infinite() && start2 < 0.0);
        assert!((opacity2 - 1.0).abs() < f32::EPSILON);

        // 再开启：prev 的 start 为 NEG_INFINITY，elapsed 极大，opacity 钳位到 1.0，不闪
        let ((idx3, start3), opacity3) = fade_frame(Some((1, start2)), 1, true, 0.07);
        assert_eq!(idx3, 1);
        assert!(start3.is_infinite() && start3 < 0.0);
        assert!((opacity3 - 1.0).abs() < f32::EPSILON);
    }
}
