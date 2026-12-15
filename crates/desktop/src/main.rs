//! 桌面端入口：开窗口，把每一帧交给 [`mm_desktop::App`]。

// Windows 上不要额外弹出控制台窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use mm_agent::bridge::{Bridge, endpoint_file};
use mm_desktop::{Action, App};

struct Shell {
    app: App,
    title: String,
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // 点窗口的关闭按钮：有未保存的修改就先拦下来问。
        if ctx.input(|i| i.viewport().close_requested()) && !self.app.request_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.app.ui(ui);
        if self.app.should_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let title = self.app.window_title();
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

fn main() -> eframe::Result {
    let mut app = App::default();
    // 支持「用本程序打开」和命令行传入文件。
    if let Some(path) = std::env::args_os().nth(1) {
        app.perform(Action::OpenPath(path.into()));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([480.0, 320.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "导图",
        options,
        Box::new(move |cc| {
            let mut app = app;
            cc.egui_ctx.set_theme(egui::Theme::Light);
            // 给 AI Agent 开一个本机通道。开不起来不影响正常使用。
            let wake = cc.egui_ctx.clone();
            if let Ok(mut bridge) = Bridge::listen(move || wake.request_repaint())
                && let Some(path) = endpoint_file()
                && bridge.publish(&path).is_ok()
            {
                app.attach_agent(bridge);
            }
            Ok(Box::new(Shell {
                app,
                title: String::new(),
            }))
        }),
    )
}
