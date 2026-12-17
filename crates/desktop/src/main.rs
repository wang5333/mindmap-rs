//! 桌面端入口：开窗口，把每一帧交给 [`mm_desktop::App`]。

// Windows 上不要额外弹出控制台窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use mm_agent::bridge::{Bridge, endpoint_file};
use mm_desktop::{Action, App};
use std::sync::Arc;

struct Shell {
    app: App,
    title: String,
    /// macOS 顶部菜单栏。挂不上时为 `None`，窗口里照常画菜单栏。
    #[cfg(target_os = "macos")]
    menu: Option<mm_desktop::native_menu::NativeMenu>,
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // 点窗口的关闭按钮：有未保存的修改就先拦下来问。
        if ctx.input(|i| i.viewport().close_requested())
            && !self.app.should_close_window()
            && !self.app.request_quit()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = &self.menu {
            self.app.observe_full_screen(&ctx);
            for action in menu.take_actions() {
                self.app.perform(action);
            }
        }
        self.app.ui(ui);
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.menu {
            menu.update(&self.app);
        }
        if self.app.should_quit() || self.app.should_close_window() {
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
    if let Some(path) = endpoint_file().filter(|path| path.is_absolute()) {
        app.load_preferences(path.with_file_name("preferences.json"));
    }
    // 命令行和 Windows 的「用本程序打开」把文件路径放在参数里。
    // macOS 上双击文件或 `open -a` 发来的是「打开文件」事件而不是参数，目前收不到：
    // winit 0.30 不转发这个事件，自己接要定义 Objective-C 类，必须写 unsafe，本工作区禁用。
    if let Some(path) = mm_desktop::file_from_args(std::env::args_os()) {
        app.perform(Action::OpenPath(path));
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1200.0, 800.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true);
    if let Some(icon) = mm_desktop::app_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "导图",
        options,
        Box::new(move |cc| {
            let mut app = app;
            cc.egui_ctx
                .options_mut(|o| o.fallback_theme = egui::Theme::Light);
            // 给 AI Agent 开一个本机通道。开不起来不影响正常使用。
            let wake = cc.egui_ctx.clone();
            if let Ok(mut bridge) = Bridge::listen(move || wake.request_repaint())
                && let Some(path) = endpoint_file()
                && bridge.publish(&path).is_ok()
            {
                app.attach_agent(bridge);
            }
            #[cfg(target_os = "macos")]
            let menu = {
                let wake = cc.egui_ctx.clone();
                let menu = mm_desktop::native_menu::NativeMenu::install(&app, move || {
                    wake.request_repaint()
                })
                .ok();
                app.use_native_menu(menu.is_some());
                menu
            };
            Ok(Box::new(Shell {
                app,
                title: String::new(),
                #[cfg(target_os = "macos")]
                menu,
            }))
        }),
    )
}
