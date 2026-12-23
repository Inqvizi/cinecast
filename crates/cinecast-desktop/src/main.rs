#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;
mod ui;

use gpui::{
    px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions,
};

use crate::{app::CineCastApp, ui::assets::CineCastAssets};

fn install_panic_logger() {
    std::panic::set_hook(Box::new(|info| {
        let log_path = std::env::var_os("LOCALAPPDATA")
            .map(|p| std::path::PathBuf::from(p).join("Programs").join("CineCast").join("crash.log"))
            .unwrap_or_else(|| std::env::temp_dir().join("cinecast-crash.log"));

        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let entry = format!(
            "=== CineCast v{} crash (unix={ts}, thread={thread_name}) ===\n{info}\n\nBacktrace:\n{backtrace}\n\n",
            env!("CARGO_PKG_VERSION"),
        );

        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            use std::io::Write;
            let _ = file.write_all(entry.as_bytes());
        }
    }));
}

fn main() {
    install_panic_logger();

    // Explicitly install ring CryptoProvider so wss:// (Cloudflare Quick Tunnel) TLS always succeeds.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let platform = gpui_platform::current_platform(false);
    Application::with_platform(platform)
        .with_assets(CineCastAssets)
        .run(|cx: &mut App| {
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
