pub mod commands;
pub mod config;
pub mod error;
pub mod media;
pub mod player;
pub mod process;
pub mod server;
pub mod state;
pub mod tunnel;

use std::path::PathBuf;

use tauri::{DragDropEvent, Emitter, Manager, RunEvent, WindowEvent};
use tracing::{error, info};

use crate::{
    config::ServerConfig, process::ProcessRegistry, server::build_router, state::AppState,
};

fn resolve_frontend_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("dist");
            if bundled.is_dir() {
                return bundled;
            }
        }
    }

    let dev_dist = PathBuf::from("../dist");
    if dev_dist.is_dir() {
        return dev_dist;
    }

    PathBuf::from("dist")
}

async fn run_embedded_server(state: AppState) {
    let preferred = state.config.preferred_port;
    let bind_addr = format!("0.0.0.0:{preferred}");

    let listener = match tokio::net::TcpListener::bind(&bind_addr).await {
        Ok(l) => l,
        Err(err) => {
            error!(addr = %bind_addr, error = %err, "preferred port unavailable, binding ephemeral port");
            match tokio::net::TcpListener::bind("0.0.0.0:0").await {
                Ok(l) => l,
                Err(fallback_err) => {
                    error!(error = %fallback_err, "failed to bind embedded Axum server");
                    return;
                }
            }
        }
    };

    if let Ok(local_addr) = listener.local_addr() {
        state.set_bound_port(local_addr.port());
        info!(port = local_addr.port(), "CineCast embedded Axum server listening");
    }

    let cancel = state.cancel.clone();
    let router = build_router(state);

    if let Err(err) =
        axum::serve(listener, router).with_graceful_shutdown(cancel.cancelled_owned()).await
    {
        error!(error = %err, "embedded Axum server exited with error");
    }
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("cinecast_lib=info,info")),
        )
        .try_init();

    let config = ServerConfig::new_default();
    let frontend_dir = resolve_frontend_dir();
    let app_state = AppState::new(config, frontend_dir);
    let server_state = app_state.clone();
    let cleanup_state = app_state.clone();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::get_host_bootstrap,
            commands::pick_media_file,
            commands::load_media_path,
            commands::upload_local_subtitle,
            commands::get_tunnel_status,
            commands::start_tunnel,
            commands::stop_tunnel,
            commands::get_mpv_status,
            commands::mpv_open,
            commands::mpv_sync,
            commands::mpv_set_volume,
            commands::mpv_set_tracks,
            commands::mpv_stop,
        ])
        .setup(move |app| {
            let main_window = app.get_webview_window("main");
            if let Some(window) = main_window {
                let emitter = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                        let string_paths: Vec<String> =
                            paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                        let _ = emitter.emit("cinecast://file-drop", string_paths);
                    }
                });
            }

            tauri::async_runtime::spawn(run_embedded_server(server_state));
            Ok(())
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(err) => {
            error!(error = %err, "failed to build Tauri application");
            return;
        }
    };

    app.run(move |_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            cleanup_state.cancel.cancel();
            let processes = cleanup_state.processes.clone();
            let temp_dir = cleanup_state.config.temp_dir.clone();
            tauri::async_runtime::block_on(async move {
                processes.kill_all().await;
            });
            ProcessRegistry::cleanup_temp_dir(&temp_dir);
        }
    });
}
