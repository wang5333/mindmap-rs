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
            ui.horizontal_wrapped(|ui| {
                let presets: [(u32, &str); 6] = [
                    (0, "直角"),
                    (8, "圆角 8"),
                    (16, "圆角 16"),
                    (32, "圆角 32"),
                    (64, "圆角 64"),
                    (128, "圆角 128"),
                ];
                for &(n, label) in &presets {
                    let selected = self.session.view().raster.radius == n;
                    if ui.selectable_label(selected, label).clicked() {
                        self.run("export.image.radius", json!({"radius": n}));
                    }
                }
            });

            let mut enabled = self.session.view().raster.shadow;
            if ui.checkbox(&mut enabled, "投影").changed() {
                self.run("export.image.shadow", json!({"shadow": enabled}));
            }
            let mut enabled = self.session.view().raster.date;
            if ui.checkbox(&mut enabled, "添加当前日期").changed() {
                self.run("export.image.date", json!({"date": enabled}));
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
