mod commands;
mod credentials;
mod db;
mod hf;
mod install;
#[cfg(windows)]
mod job;
mod models;
mod params;
mod presets;
mod release;
mod server;
mod sync;
mod validation;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        let _ = std::fs::write(
            std::env::temp_dir().join("basalt-station-crash.log"),
            format!("{info}"),
        );
    }));

    let result = tauri::Builder::default()
        .setup(|app| {
            // A source checkout keeps using the repository's data folders.
            // An installed bundle has no frontend/ or src-tauri/ beside its
            // executable, so keep writable runtime data in the per-user app
            // data directory instead of a build-machine path.
            let source_checkout = std::env::current_exe()
                .ok()
                .and_then(|exe| presets::find_repo_root(&exe))
                .is_some();
            if !source_checkout && std::env::var_os("BASALT_STATION_ROOT").is_none() {
                let root = app.path().app_data_dir()?;
                std::fs::create_dir_all(&root)?;
                presets::set_repo_root(root);
            }
            Ok(())
        })
        .manage(commands::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_state,
            commands::scan_models,
            commands::list_presets,
            commands::save_preset,
            commands::delete_preset,
            commands::get_capabilities,
            commands::build_preview,
            commands::apply_json,
            commands::drain_logs,
            commands::get_progress,
            commands::get_status,
            commands::check_for_basalt_update,
            commands::apply_basalt_update,
            commands::restart_app,
            commands::start_server,
            commands::stop_server,
            commands::dashboard_stats,
            commands::set_stats_webview,
            commands::close_stats_webview,
            commands::stats_ready,
            hf::get_app_settings,
            hf::save_app_settings,
            hf::clear_hf_cache,
            hf::author_avatar,
            hf::device_info,
            hf::hf_search,
            hf::hf_recommended,
            hf::hf_detail,
            hf::start_download,
            hf::list_downloads,
            hf::cancel_download,
            hf::library_scan,
        ])
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("error while running Basalt Station: {error}");
        std::process::exit(1);
    }
}
