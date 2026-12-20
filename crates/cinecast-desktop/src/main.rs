#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;
mod ui;

use gpui::{
    px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions,
};

use crate::app::CineCastApp;

fn main() {
    let platform = gpui_platform::current_platform(false);
    Application::with_platform(platform).run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1240.0), px(760.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_decorations: Some(WindowDecorations::Client),
            titlebar: Some(TitlebarOptions {
                title: Some("CineCast".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_min_size: Some(size(px(860.0), px(520.0))),
            ..Default::default()
        };

        cx.open_window(options, |_, cx| cx.new(CineCastApp::new))
            .detach();
    });
}
