use super::{Action, App, egui};
use serde_json::json;
impl App {
    pub(super) fn zen_bar(&mut self, ui: &mut egui::Ui) {
        if self.session.view().zen.is_some() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("退出专注").clicked() {
                    self.perform(Action::ToggleZen);
                }
                self.zen_appearance(ui);
                self.zen_timer(ui);
                if ui
                    .selectable_label(self.session.view().zen_popup == Some("marker"), "标记")
                    .clicked()
                {
                    self.run("zen.markerPopover", json!({}));
                }
                if ui
                    .selectable_label(self.session.view().zen_popup == Some("style"), "样式")
                    .clicked()
                {
                    self.run("zen.stylePopover", json!({}));
                }
                if ui.button("快捷键").clicked() {
                    self.run("zen.shortcuts", json!({}));
                }
                if let Some(message) = &self.status {
                    ui.label(message);
                }
            });
        }
    }
}

fn colors(style: &str) -> Option<[egui::Color32; 4]> {
    match style {
        // 浅色：暖白背景、柔和蓝填充、深灰文字、中灰线条
        "light" => Some([
            egui::Color32::from_rgb(255, 252, 245), // 背景
            egui::Color32::from_rgb(200, 225, 245), // 主题填充
            egui::Color32::from_rgb(40, 40, 40),    // 文字
            egui::Color32::from_rgb(115, 115, 115), // 线条
        ]),
        // 深色：深蓝黑背景、深青填充、浅灰文字、暗灰线条
        "dark" => Some([
            egui::Color32::from_rgb(18, 18, 30),    // 背景
            egui::Color32::from_rgb(25, 67, 76),    // 主题填充
            egui::Color32::from_rgb(210, 210, 210), // 文字
            egui::Color32::from_rgb(132, 161, 175), // 线条
        ]),
        // 极简白：纯白背景、极淡灰填充、纯黑文字、浅灰线条
        "white" => Some([
            egui::Color32::from_rgb(255, 255, 255), // 背景
            egui::Color32::from_rgb(230, 230, 230), // 主题填充
            egui::Color32::from_rgb(0, 0, 0),       // 文字
            egui::Color32::from_rgb(140, 140, 140), // 线条
        ]),
        // 极简黑：纯黑背景、暗灰填充、纯白文字、深灰线条
        "black" => Some([
            egui::Color32::from_rgb(0, 0, 0),       // 背景
            egui::Color32::from_rgb(40, 40, 40),    // 主题填充
            egui::Color32::from_rgb(255, 255, 255), // 文字
            egui::Color32::from_rgb(140, 140, 140), // 线条
        ]),
        _ => None,
    }
}

impl App {
    fn zen_appearance(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("外观", |ui| {
            let styles: &[(&str, &str)] = &[
                ("original", "原始"),
                ("light", "浅色"),
                ("dark", "深色"),
                ("white", "极简白"),
                ("black", "极简黑"),
            ];
            for &(key, label) in styles {
                let selected = self.session.view().zen_style == key;
                if ui.selectable_label(selected, label).clicked() {
                    self.run("zen.appearance", json!({"style": key}));
                    ui.close();
                }
            }
        });
    }
    pub(super) fn zen_colors(&self) -> Option<[egui::Color32; 4]> {
        let v = self.session.view();
        v.zen.and_then(|_| colors(v.zen_style))
    }
}

impl App {
    pub(super) fn zen_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.session.view().zen_keys {
            return;
        }
        let mut open = true;
        egui::Window::new("专注快捷键")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                for (name, key) in mm_session::commands::zen_keys() {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        ui.label(key);
                    });
                }
                if ui.button("收起提示").clicked() {
                    self.run("zen.shortcuts", json!({"enabled": false}));
                }
            });
        if !open {
            self.run("zen.shortcuts", json!({"enabled": false}));
        }
    }
}

impl App {
    fn zen_timer(&mut self, ui: &mut egui::Ui) {
        if self.session.view().zen_timer {
            let secs = self.session.view().focus_seconds();
            let h = secs / 3600;
            let m = (secs % 3600) / 60;
            let s = secs % 60;
            ui.label(format!("今日专注 {:02}:{:02}:{:02}", h, m, s));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        if ui
            .button(if self.session.view().zen_timer {
                "隐藏计时"
            } else {
                "显示计时"
            })
            .clicked()
        {
            self.run("zen.timer", json!({}));
        }
    }
}
