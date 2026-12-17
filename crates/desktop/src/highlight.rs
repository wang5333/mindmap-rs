//! 高亮来自查询结果，不改文档。切换画布时清除，编辑后按相同条件重新查询。
use crate::App;
use eframe::egui;
use mm_model::TopicKey;
use mm_session::Args;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) struct Highlight {
    command: &'static str,
    value: String,
    sheet: String,
    epoch: u64,
    revision: u64,
    keys: HashSet<TopicKey>,
}

impl App {
    pub(super) fn set_highlight(&mut self, command: &'static str, result: &Value) {
        let doc = self.session.doc();
        self.highlight = result["value"].as_str().map(|value| Highlight {
            command,
            value: value.into(),
            sheet: result["sheet"].as_str().unwrap_or_default().into(),
            epoch: self.epoch,
            revision: doc.revision(),
            keys: result["topics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| doc.find(id.as_str()?))
                .collect(),
        });
    }

    pub(super) fn is_dimmed(&self, key: TopicKey) -> bool {
        self.highlight
            .as_ref()
            .is_some_and(|h| !h.keys.is_empty() && !h.keys.contains(&key))
    }

    pub(super) fn highlight_bar(&mut self, ui: &mut egui::Ui) {
        let Some(active) = &self.highlight else {
            return;
        };
        let doc = self.session.doc();
        if active.epoch != self.epoch
            || doc
                .sheets()
                .get(self.sheet)
                .is_none_or(|s| s.id != active.sheet)
        {
            self.highlight = None;
            return;
        }
        let command = active.command;
        let (param, kind) = if command == "marker.highlight" {
            ("marker", "标记")
        } else {
            ("label", "标签")
        };
        if doc.revision() != active.revision {
            let mut args = Args::new();
            args.insert("sheet".into(), json!(self.sheet));
            args.insert(param.into(), json!(active.value));
            match self.session.run(command, &args) {
                Ok(result) => self.set_highlight(command, &result),
                Err(_) => self.highlight = None,
            }
        }
        let Some(active) = &self.highlight else {
            return;
        };
        let mut clear = false;
        egui::Panel::top("highlight").show(ui, |ui| {
            ui.horizontal(|ui| {
                clear = ui.button("取消高亮").clicked();
                ui.label(format!("匹配 {} 个主题", active.keys.len()));
                ui.add(egui::Label::new(format!("{kind}  {}", active.value)).truncate());
            });
        });
        if clear {
            self.run(command, json!({}));
        }
    }

    pub(super) fn highlight_controls(&mut self, ui: &mut egui::Ui) {
        let Some(node) = self
            .selected_key()
            .and_then(|key| self.session.doc().topic(key))
        else {
            return;
        };
        let mut picked = None;
        if let Some(labels) = node.extra.get("labels").and_then(Value::as_array) {
            for label in labels.iter().filter_map(Value::as_str) {
                if ui.button(format!("高亮标签 · {label}")).clicked() {
                    picked = Some(("label.highlight", json!({"label":label})));
                }
            }
        }
        if let Some(markers) = node.extra.get("markers").and_then(Value::as_array) {
            for marker in markers
                .iter()
                .filter_map(|item| item.get("markerId")?.as_str())
            {
                if ui.button(format!("高亮标记 · {marker}")).clicked() {
                    picked = Some(("marker.highlight", json!({"marker":marker})));
                }
            }
        }
        if let Some((id, args)) = picked {
            self.commit_edit();
            self.run(id, args);
        }
    }
}
