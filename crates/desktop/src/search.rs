//! 查找栏只保留当前预览。查找顺序、匹配条件和实际替换都由引擎负责。

use crate::App;
use eframe::egui;
use mm_format_xmind::Access;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Search {
    pub(super) focus: bool,
    text: String,
    replacement: String,
    case_sensitive: bool,
    exact: bool,
    notes: bool,
    hit: Option<Hit>,
}

struct Hit {
    revision: u64,
    index: usize,
    count: usize,
    preview: String,
    protected: bool,
}

fn skipped_notes(result: &Value) -> String {
    match result["skippedNotes"].as_u64() {
        Some(n) if n > 0 => format!("  已跳过 {n} 条没有纯文本的笔记"),
        _ => String::new(),
    }
}

impl Search {
    fn args(&self) -> Value {
        json!({
            "text": self.text,
            "caseSensitive": self.case_sensitive,
            "exact": self.exact,
            "includeNotes": self.notes,
        })
    }

    fn find(&mut self, app: &mut App, mut index: usize) {
        self.hit = None;
        let mut args = self.args();
        args["occurrence"] = json!(index);
        let Some(mut result) = app.run("doc.search", args.clone()) else {
            return;
        };
        let count = result["count"].as_u64().unwrap_or_default() as usize;
        let skipped = skipped_notes(&result);
        if count == 0 {
            app.status = Some(format!("没有找到「{}」{skipped}", self.text));
            return;
        }
        // 替换掉最后一处后，回到开头。
        if index >= count {
            index = 0;
            args["occurrence"] = json!(0);
            let Some(first) = app.run("doc.search", args) else {
                return;
            };
            result = first;
        }
        if !skipped.is_empty() {
            app.status = Some(skipped);
        }
        let row = &result["match"];
        let Some(id) = row["id"].as_str() else { return };
        if let Some(sheet) = app
            .session
            .doc()
            .sheets()
            .iter()
            .position(|s| row["sheet"] == s.id)
        {
            app.switch_sheet(sheet);
        }
        app.center_root = false;
        app.reveal = Some(id.into());
        app.select_one(Some(id.into()));
        let kind = if row["field"] == "note" {
            "笔记"
        } else {
            "标题"
        };
        let part = |name: &str| row[name].as_str().unwrap_or_default();
        self.hit = Some(Hit {
            revision: app.session.doc().revision(),
            index,
            count,
            preview: format!(
                "{kind}  {}【{}】{}",
                part("before"),
                part("matched"),
                part("after")
            )
            .replace(['\r', '\n'], " "),
            protected: row["protected"] == true,
        });
    }

    fn replace(&mut self, app: &mut App, all: bool) {
        let mut args = self.args();
        args["replacement"] = json!(self.replacement);
        let index = self.hit.as_ref().map_or(0, |hit| hit.index);
        if all {
            args["all"] = json!(true);
        } else {
            args["occurrence"] = json!(index);
        }
        let Some(result) = app.run("edit.findReplace", args) else {
            return;
        };
        let replaced = result["replaced"].as_u64().unwrap_or_default();
        self.hit = None;
        if let Some(next) = result["nextOccurrence"].as_u64() {
            self.find(app, next as usize);
        }
        app.status = Some(format!("已替换 {replaced} 处{}", skipped_notes(&result)));
    }
}

impl App {
    pub(super) fn search_bar(&mut self, ui: &mut egui::Ui) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        if search
            .hit
            .as_ref()
            .is_some_and(|h| h.revision != self.session.doc().revision())
        {
            search.hit = None;
        }
        let mut close = false;
        let mut next = false;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("查找");
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut search.text)
                        .desired_width(220.0)
                        .hint_text("在所有画布中查找"),
                )
                .labelled_by(label.id);
            if search.focus {
                input.request_focus();
                search.focus = false;
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            next = ui.button("下一个").clicked() || enter;
            if next {
                input.request_focus();
            }
            let case = ui.checkbox(&mut search.case_sensitive, "区分大小写");
            let exact = ui
                .checkbox(&mut search.exact, "精确匹配")
                .on_hover_text("只匹配整个标题或整条笔记");
            let notes = ui
                .checkbox(&mut search.notes, "包含笔记")
                .on_hover_text("仅搜索笔记的纯文本内容");
            if input.changed() || case.changed() || exact.changed() || notes.changed() {
                search.hit = None;
            }
            close = ui.button("关闭").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if close {
            return;
        }
        if next && !search.text.is_empty() {
            let index = search.hit.as_ref().map_or(0, |h| (h.index + 1) % h.count);
            search.find(self, index);
        }
        let editable = matches!(self.session.access(), Access::Editable);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("换成");
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut search.replacement)
                        .desired_width(220.0)
                        .hint_text("留空即删除匹配文字"),
                )
                .labelled_by(label.id);
            let single = editable && search.hit.as_ref().is_some_and(|h| !h.protected);
            if ui.add_enabled(single, egui::Button::new("替换")).clicked()
                || (single && input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                search.replace(self, false);
            }
            if ui
                .add_enabled(
                    editable && !search.text.is_empty(),
                    egui::Button::new("全部替换"),
                )
                .on_hover_text("替换所有画布中的匹配，一次撤销")
                .clicked()
            {
                search.replace(self, true);
            }
            if let Some(hit) = &search.hit {
                ui.label(format!("{} / {}", hit.index + 1, hit.count));
                if hit.protected {
                    ui.label("富文本只可查找");
                }
                ui.add(egui::Label::new(&hit.preview).truncate());
            }
        });
        self.search = Some(search);
    }
}
