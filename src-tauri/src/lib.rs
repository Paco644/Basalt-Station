mod app_state;
mod commands;
mod credentials;
mod cuda;
mod db;
mod diagnostics;
mod engine;
mod hf;
mod hf_downloads;
mod hf_library;
mod install;
#[cfg(windows)]
mod job;
mod models;
mod pack_tools;
mod params;
mod presets;
mod release;
mod runner;
mod runtime;
mod schema;
mod server;
mod sync;
mod validation;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        let _ = std::fs::write(
            std::env::temp_dir().join("basalt-studio-crash.log"),
            format!("{info}"),
        );
    }));

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|_app| {
            // A source checkout keeps using the repository's data folders.
            // An installed bundle keeps its writable runtime data beside the
            // executable, in the folder chosen by the Windows installer.
            let exe = std::env::current_exe().ok();
            let source_checkout = exe.as_deref().and_then(presets::find_repo_root).is_some();
            if !source_checkout && std::env::var_os("BASALT_STUDIO_ROOT").is_none() {
                let root = exe
                    .as_deref()
                    .and_then(presets::install_root)
                    .ok_or_else(|| {
                        std::io::Error::other("could not determine the installation directory")
                    })?;
                for directory in ["models", "configs", "basalt", "engines"] {
                    std::fs::create_dir_all(root.join(directory))?;
                }
                presets::set_repo_root(root);
            }
            Ok(())
        })
        .manage(commands::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_state,
            commands::get_engine_info,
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
            commands::set_window_title,
            commands::restart_app,
            commands::setup_basalt,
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
            hf_downloads::start_download,
            hf_downloads::list_downloads,
            hf_downloads::cancel_download,
            hf_downloads::pause_download,
            hf_downloads::resume_download,
            hf_library::library_scan,
            pack_tools::delete_pack,
            pack_tools::open_models_folder,
            diagnostics::run_doctor,
            diagnostics::run_config_check,
            diagnostics::run_gpu_plan,
            diagnostics::run_startup_diagnostics,
        ])
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("error while running Basalt Studio: {error}");
        std::process::exit(1);
    }
}
