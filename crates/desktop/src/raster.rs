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
