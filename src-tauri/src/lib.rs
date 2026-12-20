pub mod agent;
pub mod appinfo;
pub mod browser;
pub mod commands;
pub mod db;
pub mod error;
pub mod export;
pub mod paths;
pub mod providers;
pub mod state;
pub mod types;

use state::AppState;
use std::sync::Arc;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| "flux_code_lib=info,tauri=warn".into()),
                )
                .init();
            let paths = paths::AppPaths::init(app.handle())?;
            let (conn, init_error) = match db::open(&paths.db_path) {
                Ok(conn) => {
                    let _ = db::mark_stale_sessions(&conn);
                    (conn, None)
                }
                Err(err) => {
                    tracing::error!(
                        "database startup failed: {} ({:?})",
                        err.message,
                        err.detail
                    );
                    // Keep the app window available so the UI can show the
                    // actionable error. The on-disk database is left untouched.
                    let placeholder = rusqlite::Connection::open_in_memory()
                        .expect("in-memory sqlite database");
                    (placeholder, Some(err))
                }
            };
            let state = Arc::new(AppState::with_init_error(paths, conn, init_error));
            app.manage(state);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::get_app_info,
            commands::has_active_work,
            commands::save_settings,
            commands::get_settings,
            commands::list_chats,
            commands::create_chat,
            commands::get_chat,
            commands::rename_chat,
            commands::delete_chat,
            commands::delete_all_chats,
            commands::set_chat_folder,
            commands::set_chat_options,
            commands::send_message,
            commands::stop_turn,
            commands::permission_reply,
            commands::ask_reply,
            commands::approve_plan,
            commands::compact_chat,
            commands::get_change_diff,
            commands::restore_turn,
            commands::accept_change,
            commands::reject_change,
            commands::terminal_start,
            commands::terminal_list,
            commands::terminal_output,
            commands::terminal_stop,
            commands::terminal_clear,
            commands::list_providers,
            commands::all_models,
            commands::connect_provider,
            commands::refresh_provider_models,
            commands::disconnect_provider,
            commands::get_search_providers,
            commands::connect_search_provider,
            commands::disconnect_search_provider,
            commands::add_custom_provider,
            commands::update_custom_provider,
            commands::remove_custom_provider,
            commands::set_enabled_models,
            commands::add_manual_model,
            commands::set_effort_override,
            commands::search_files,
            commands::read_flux_md,
            commands::write_flux_md,
            commands::export_chat,
            commands::open_path,
            commands::reveal_path,
            commands::browser_show,
            commands::browser_set_bounds,
            commands::browser_hide,
            commands::browser_navigate,
            commands::browser_reload,
            commands::browser_history,
            commands::browser_state,
            commands::default_folder,
            commands::path_exists,
            commands::save_text_file,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Flux Code");
    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<Arc<AppState>>() {
                agent::terminal::kill_all_running(state.inner().as_ref());
            }
        }
    });
}
