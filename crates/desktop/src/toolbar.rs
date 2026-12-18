//! 窗口工具栏。六枚图标为本项目原创，直接用线段和圆绘制。
use crate::{Action, App};
use eframe::egui::{self, vec2};
use serde_json::json;

fn draw(p: &egui::Painter, c: egui::Pos2, s: egui::Stroke, a: &Action) {
    let line = |x, y, u, v| {
        p.line_segment([c + vec2(x, y), c + vec2(u, v)], s);
    };
    match a {
        Action::Undo | Action::Redo => {
            let d = if *a == Action::Undo { 1.0 } else { -1.0 };
            line(-8. * d, -3., -3. * d, -8.);
            line(-8. * d, -3., -3. * d, 2.);
            line(-8. * d, -3., 4. * d, -3.);
            line(4. * d, -3., 8. * d, 1.);
            line(8. * d, 1., 8. * d, 6.);
        }
        Action::AddChild => {
            p.circle_stroke(c + vec2(-6., -6.), 2.5, s);
            line(-6., -3., -6., 4.);
            line(-6., 4., -2., 4.);
            line(0., 4., 8., 4.);
            line(4., 0., 4., 8.);
        }
        Action::ZoomIn | Action::ZoomOut => {
            p.circle_stroke(c - vec2(2., 2.), 6.5, s);
            line(3., 3., 8., 8.);
            line(-5., -2., 1., -2.);
            if *a == Action::ZoomIn {
                line(-2., -5., -2., 1.);
            }
        }
        Action::TogglePanel => {
            line(-8., -7., 8., -7.);
            line(8., -7., 8., 7.);
            line(8., 7., -8., 7.);
            line(-8., 7., -8., -7.);
            line(2., -7., 2., 7.);
        }
        _ => {}
    }
}

impl App {
    fn floating_toolbar_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("浮动工具栏", |ui| {
            let current = self.session.floating_toolbar_mode();
            for &(mode, label) in &[
                ("always", "始终"),
                ("reclick", "再次点击"),
                ("never", "从不"),
            ] {
                let selected = current == mode;
                if ui.selectable_label(selected, label).clicked() {
                    self.run("pref.floatingToolbar", json!({"mode": mode}));
                    ui.close();
                    break;
                }
            }
        });
    }
    fn appearance_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("外观", |ui| {
            let modes: [(&str, &str); 3] =
                [("auto", "跟随系统"), ("default", "浅色"), ("dark", "深色")];
            for (mode, label) in modes {
                let clicked = ui
                    .selectable_label(self.session.appearance() == mode, label)
                    .clicked();
                if clicked {
                    self.run("pref.appearance", json!({"mode": mode}));
                    self.apply_appearance(ui.ctx());
                    ui.close();
                    break;
                }
            }
        });
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let menus = self.menus();
        let show_text = self.session.toolbar_text();
        ui.horizontal_wrapped(|ui| {
            for action in [
                Action::Undo,
                Action::Redo,
                Action::AddChild,
                Action::ZoomOut,
                Action::ZoomIn,
                Action::TogglePanel,
            ] {
                let Some(entry) = menus
                    .iter()
                    .flat_map(|m| m.entries())
                    .find(|e| e.action == action)
                else {
                    continue;
                };
                let enabled = entry.enabled
                    && self.editing.is_none()
                    && self.rename.is_none()
                    && self.pending.is_none();
                let label = show_text.then(|| {
                    ui.painter().layout_no_wrap(
                        entry.label.to_owned(),
                        egui::TextStyle::Button.resolve(ui.style()),
                        egui::Color32::WHITE,
                    )
                });
                let width = 32.0 + label.as_ref().map_or(0.0, |g| g.size().x + 6.0);
                let response = ui.add_enabled(
                    enabled,
                    egui::Button::new("").min_size(egui::vec2(width, 32.0)),
                );
                let mut color = ui.style().interact(&response).fg_stroke.color;
                if !enabled {
                    color = color.gamma_multiply(0.4);
                }
                let icon_center = response.rect.left_center() + egui::vec2(16.0, 0.0);
                let stroke = egui::Stroke::new(1.5, color);
                draw(ui.painter(), icon_center, stroke, &action);
                if let Some(label) = label {
                    let pos = icon_center + vec2(13.0, -label.size().y / 2.0);
                    ui.painter()
                        .galley_with_override_text_color(pos, label, color);
                }
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        enabled,
                        format!("工具栏·{}", entry.label),
                    )
                });
                if response.on_hover_text(entry.label).clicked() {
                    self.perform(action);
                }
            }
            self.appearance_menu(ui);
            self.floating_toolbar_menu(ui);
            self.raster_menu(ui);
        });
    }
}
