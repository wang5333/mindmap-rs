use super::{Action, App, egui};
impl App {
    pub(super) fn zen_bar(&mut self, ui: &mut egui::Ui) {
        if self.session.view().zen.is_some() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("退出专注").clicked() {
                    self.perform(Action::ToggleZen);
                }
                if let Some(message) = &self.status {
                    ui.label(message);
                }
            });
        }
    }
}
