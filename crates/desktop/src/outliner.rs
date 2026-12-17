//! 主工作区的大纲按文档顺序显示，不受画布的视觉排列影响。
use crate::{Action, App};
use eframe::egui::{self, Key, Modifiers};
use mm_model::TopicKey;

impl App {
    fn outline_rows(&self) -> Vec<(TopicKey, usize)> {
        let doc = self.session.doc();
        let Some(sheet) = doc.sheets().get(self.sheet) else {
            return Vec::new();
        };
        let mut stack = vec![(sheet.root, 0)];
        let mut rows = Vec::new();
        while let Some((key, depth)) = stack.pop() {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            rows.push((key, depth));
            if !topic.folded {
                stack.extend(topic.children().iter().rev().map(|&k| (k, depth + 1)));
            }
        }
        rows
    }
    pub(super) fn outline_step(&mut self, down: bool) {
        let rows = self.outline_rows();
        let selected = self.selected_key();
        let index = rows
            .iter()
            .position(|(k, _)| Some(*k) == selected)
            .map_or(0, |i| if down { i + 1 } else { i.saturating_sub(1) });
        if let Some((key, _)) = rows.get(index) {
            self.select_one(self.id_of(*key));
            self.reveal = self.selected.clone();
        }
    }
    pub(super) fn outliner(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("大纲视图");
            if ui.button("标题末尾").clicked()
                && let Some(id) = self.selected.clone()
            {
                self.run("outline.moveToEnd", serde_json::json!({"topic":id}));
            }
            if ui.button("下一个同级").clicked()
                && let Some(id) = self.selected.clone()
            {
                self.commit_edit();
                self.run(
                    "outline.moveToNextSameLevel",
                    serde_json::json!({"topic":id}),
                );
            }
            if ui.button("返回画布").clicked() {
                self.commit_edit();
                self.perform(Action::MindMap);
            }
        });
        if let Some(edit) = self.editing.as_mut() {
            let (enter, esc) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::Enter),
                    i.consume_key(Modifiers::NONE, Key::Escape),
                )
            });
            let r = ui.add(
                egui::TextEdit::multiline(&mut edit.text)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY),
            );
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.set_label("大纲主题标题"));
            if edit.focus {
                r.request_focus();
                edit.focus = false;
            }
            edit.apply_caret(ui.ctx(), r.id);
            if esc {
                self.cancel_edit();
            } else if enter || r.lost_focus() {
                self.commit_edit();
            }
        }
        let rows = self.outline_rows();
        let selected = self.selected_key();
        let height = ui
            .spacing()
            .interact_size
            .y
            .max(ui.text_style_height(&egui::TextStyle::Body));
        let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
        if let Some(id) = self.reveal.take()
            && let Some(target) = self.session.doc().find(&id)
            && let Some(index) = rows.iter().position(|(k, _)| *k == target)
        {
            scroll = scroll.vertical_scroll_offset(
                ((height + ui.spacing().item_spacing.y) * index as f32
                    - ui.available_height() / 2.0)
                    .max(0.0),
            );
        }
        let mut picked = None;
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        scroll.show_rows(ui, height, rows.len(), |ui, range| {
            for &(key, depth) in &rows[range] {
                let Some(topic) = self.session.doc().topic(key) else {
                    continue;
                };
                ui.push_id(topic.id.as_str(), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(depth.min(24) as f32 * 16.0);
                        if topic.children().is_empty() {
                            ui.add_space(20.0);
                        } else if ui
                            .small_button(if topic.folded { "＋" } else { "−" })
                            .clicked()
                        {
                            picked = Some((topic.id.clone(), Some(Action::ToggleFold)));
                        }
                        let title = topic.title_str().replace('\n', " ");
                        let r = ui.selectable_label(
                            selected == Some(key) || self.multiple.contains(&key),
                            if title.is_empty() {
                                "（无标题）"
                            } else {
                                &title
                            },
                        );
                        if r.clicked() {
                            picked = Some((
                                topic.id.clone(),
                                r.double_clicked().then_some(Action::StartEdit),
                            ));
                        }
                    })
                });
            }
        });
        if let Some((id, action)) = picked {
            self.commit_edit();
            self.select_one(Some(id));
            if let Some(action) = action {
                self.perform(action);
            }
        }
    }
}
