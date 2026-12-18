use super::{Action, App, egui, json};
impl App {
    pub(super) fn raster_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("图片导出", |ui| {
            ui.horizontal(|ui| {
                ui.label("缩放倍数：");
                let current = self.session.view().raster.scale;
                for (label, val) in [("100%", 1u32), ("200%", 2), ("300%", 3)] {
                    if ui.selectable_label(current == val, label).clicked() {
                        self.run("export.image.scale", json!({"scale":val}));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for &key in &["auto", "1:1", "4:3", "16:9", "3:4", "9:16"] {
                    let label = if key == "auto" { "自动比例" } else { key };
                    if ui
                        .selectable_label(self.session.view().raster.aspect == key, label)
                        .clicked()
                    {
                        self.run("export.image.aspectRatio", json!({"aspectRatio": key}));
                    }
                }
            });
            ui.horizontal(|ui| {
                let options = [
                    ("none", "无边距", 0),
                    ("small", "小边距", 16),
                    ("medium", "中边距", 32),
                    ("large", "大边距", 64),
                ];
                for (key, label, margin) in options {
                    let active = self.session.view().raster.margin == margin;
                    if ui.selectable_label(active, label).clicked() {
                        let _ = self.run("export.image.frame", json!({"frame": key}));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("背景");
                if ui
                    .selectable_label(self.session.view().raster.background.is_none(), "跟随画布")
                    .clicked()
                {
                    self.run("export.image.background", json!({"background": "auto"}));
                }
                if ui.button("白色背景").clicked() {
                    self.run("export.image.background", json!({"background": "#ffffff"}));
                }
                let mut rgb = self
                    .session
                    .view()
                    .raster
                    .background
                    .unwrap_or([255, 255, 255]);
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    let [r, g, b] = rgb;
                    let color = format!("#{r:02x}{g:02x}{b:02x}");
                    self.run("export.image.background", json!({"background":color}));
                }
            });
            let mut enabled = self.session.view().raster.transparent;
            if ui.checkbox(&mut enabled, "PNG 透明背景").changed() {
                self.run("export.image.transparent", json!({"transparent": enabled}));
            }
            ui.separator();
            ui.horizontal(|ui| {
                for (label, action) in [
                    ("保存 PNG…", Action::ExportPng),
                    ("保存 JPEG…", Action::ExportJpeg),
                ] {
                    if ui.button(label).clicked() {
                        ui.close();
                        self.perform(action);
                    }
                }
            });
        });
    }
}
