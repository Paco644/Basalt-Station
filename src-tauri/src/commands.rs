//! Tauri command layer over the (previously GPUI-coupled) core modules.
//! All behaviour mirrors the old `StationView`: presets are JSON files in
//! `configs/`, packs are scanned from `models/`, the config is built by
//! `server::build_config`, logs flow through `install::LogBuf` and the
//! First setup detects the GPU and installs a compatible engine when Basalt is not ready.

use crate::{engine, install, models, params, presets, release, server};
use serde::Serialize;
use std::path::Path;
use tauri::{LogicalPosition, LogicalSize, Manager, WebviewUrl};
use wait_timeout::ChildExt;

pub use crate::app_state::AppState;

/// Always clear the shared progress indicator, including error returns from
/// downloads and environment setup.
struct ClearProgressOnDrop<'a>(&'a release::Progress);

impl Drop for ClearProgressOnDrop<'_> {
    fn drop(&mut self) {
        if let Ok(mut progress) = self.0.lock() {
            *progress = None;
        }
    }
}

pub(crate) fn find_pack(file: &str) -> Option<models::PackInfo> {
    models::scan_cached(&presets::models_dir(), false)
        .into_iter()
        .find(|p| p.file == file)
}

fn basalt_ready() -> bool {
    let dir = presets::basalt_dir();
    dir.join("bin").join("basalt.exe").is_file() && dir.join(".venv").join("pyvenv.cfg").is_file()
}

fn installed_version_from_state() -> Result<String, String> {
    Ok(release::load_state()
        .map_err(|error| error.to_string())?
        .basalt_version)
}

fn installed_version() -> Result<String, String> {
    let saved = release::load_state().map_err(|error| error.to_string())?;
    let variant = if saved.basalt_variant.is_empty() {
        engine::EngineVariant::from_tag(&saved.basalt_version).as_str()
    } else {
        saved.basalt_variant.as_str()
    };
    if let Ok(conn) = crate::db::open() {
        if let Some(record) = crate::db::engine_install_get(&conn, variant) {
            return Ok(record.version);
        }
        if !saved.basalt_version.is_empty() && variant != "unknown" {
            let _ = crate::db::engine_install_upsert(
                &conn,
                variant,
                &saved.basalt_version,
                &saved.basalt_repo,
                &saved.basalt_environment,
                &saved.basalt_asset,
            );
            if let Some(record) = crate::db::engine_install_get(&conn, variant) {
                return Ok(record.version);
            }
        }
    }
    Ok(saved.basalt_version)
}

const ENGINE_INFO_CACHE_SECS: u64 = 300;

fn cached_engine_info() -> Option<engine::EngineInfo> {
    let expected_version = installed_version().ok()?;
    let conn = crate::db::open().ok()?;
    let value = crate::db::cache_get(&conn, "engine", "active", ENGINE_INFO_CACHE_SECS)?;
    let info: engine::EngineInfo = serde_json::from_value(value).ok()?;
    if !expected_version.is_empty() && info.version != expected_version {
        return None;
    }
    Some(info)
}

fn detect_and_cache_engine_info(directory: &Path, fallback: String) -> engine::EngineInfo {
    let info = engine::detect_engine_info(directory, &fallback);
    if !info.version.is_empty() || info.gpu_architecture != engine::EngineVariant::Unknown {
        if let Ok(conn) = crate::db::open() {
            if let Ok(value) = serde_json::to_value(&info) {
                crate::db::cache_put_best_effort(&conn, "engine", "active", &value);
            }
        }
    }
    info
}

fn invalidate_engine_cache() {
    if let Ok(conn) = crate::db::open() {
        let _ = conn.execute(
            "DELETE FROM hf_cache WHERE kind = 'engine' AND key = 'active'",
            [],
        );
    }
}

fn record_engine_install(target: &release::ReleaseTarget) {
    if let Ok(conn) = crate::db::open() {
        let _ = crate::db::engine_install_upsert(
            &conn,
            target.variant.as_str(),
            &target.tag,
            &target.repository,
            target.environment.as_str(),
            &target.asset_name,
        );
    }
}

fn refresh_engine_info(state: &AppState) -> Result<engine::EngineInfo, String> {
    if let Some(info) = cached_engine_info() {
        *crate::sync::lock(&state.engine_info)? = Some(info.clone());
        return Ok(info);
    }
    let fallback = installed_version().unwrap_or_default();
    let info = detect_and_cache_engine_info(&presets::basalt_dir(), fallback);
    *crate::sync::lock(&state.engine_info)? = Some(info.clone());
    Ok(info)
}

fn update_window_title(app: &tauri::AppHandle, info: &engine::EngineInfo) {
    if let Some(window) = app.get_window("main") {
        let _ = window.set_title(&info.title_label());
    }
}

#[tauri::command]
pub async fn get_engine_info(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<engine::EngineInfo, String> {
    if let Some(info) = cached_engine_info() {
        *crate::sync::lock(&state.engine_info)? = Some(info.clone());
        update_window_title(&app, &info);
        return Ok(info);
    }
    let directory = presets::basalt_dir();
    let fallback = installed_version().unwrap_or_default();
    let info =
        tokio::task::spawn_blocking(move || detect_and_cache_engine_info(&directory, fallback))
            .await
            .map_err(|error| error.to_string())?;
    *crate::sync::lock(&state.engine_info)? = Some(info.clone());
    update_window_title(&app, &info);
    Ok(info)
}

/// Reap a server that exited on its own. Keeping a `Child` in the state is
/// not enough to report liveness: without `try_wait`, a crashed server would
/// look running forever and prevent another one from being started.
pub(crate) fn refresh_child(state: &AppState) -> Result<(), String> {
    let mut guard = crate::sync::lock(&state.child)?;
    let Some(child) = guard.as_mut() else {
        return Ok(());
    };
    match child.try_wait() {
        Ok(Some(status)) => {
            let detail = install::tail(&state.log_buf, 12);
            let detail = if detail.trim().is_empty() {
                "no error output".to_string()
            } else {
                detail
            };
            let error = format!("Basalt server exited unexpectedly ({status}): {detail}");
            *crate::sync::lock(&state.server_error)? = Some(error.clone());
            install::push_line(&state.log_buf, error);
            *guard = None;
            *crate::sync::lock(&state.port)? = None;
        }
        Ok(None) => {}
        Err(e) => {
            // Do not drop a live Child handle on a transient status error;
            // doing so could leave an untracked server running.
            install::push_line(
                &state.log_buf,
                format!("could not check server status: {e}"),
            );
        }
    }
    Ok(())
}

#[derive(Serialize)]
pub struct InitialState {
    pub presets: Vec<presets::Preset>,
    pub config_warnings: Vec<presets::PresetLoadIssue>,
    pub installed_version: String,
    pub engine: engine::EngineInfo,
    /// Last installed release for each engine architecture.
    pub engine_installs: Vec<crate::db::EngineInstallRecord>,
    pub basalt_installed: bool,
    /// cuBLAS 13 DLLs present (beside basalt.exe, on PATH, or in a CUDA
    /// 13 Toolkit). The setup popup also opens when the engine is
    /// installed but CUDA is not, so first-run setup installs it.
    pub cuda_installed: bool,
    pub running: bool,
    pub port: Option<u16>,
    /// Where `packs` was scanned from (shown when the list is empty).
    pub models_dir: String,
    pub configs_dir: String,
    pub basalt_dir: String,
    pub db_path: String,
}

#[tauri::command]
pub fn get_initial_state(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<InitialState, String> {
    refresh_child(&state)?;
    let engine_info = refresh_engine_info(&state)?;
    let engine_installs = crate::db::open()
        .ok()
        .and_then(|conn| crate::db::engine_installs(&conn).ok())
        .unwrap_or_default();
    update_window_title(&app, &engine_info);
    let (presets, config_warnings) = presets::load_presets_with_issues();
    Ok(InitialState {
        presets,
        config_warnings,
        installed_version: installed_version()?,
        engine: engine_info,
        engine_installs,
        basalt_installed: basalt_ready(),
        cuda_installed: crate::cuda::cublas_present(&presets::basalt_dir()),
        running: crate::sync::lock(&state.child)?.is_some(),
        port: *crate::sync::lock(&state.port)?,
        models_dir: presets::models_dir().display().to_string(),
        configs_dir: presets::configs_dir().display().to_string(),
        basalt_dir: presets::basalt_dir().display().to_string(),
        db_path: crate::db::db_path().display().to_string(),
    })
}

#[tauri::command]
pub async fn scan_models(force: Option<bool>) -> Vec<models::PackInfo> {
    let models_dir = presets::models_dir();
    tokio::task::spawn_blocking(move || models::scan_cached(&models_dir, force.unwrap_or(false)))
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub fn list_presets() -> Vec<presets::Preset> {
    presets::load_presets()
}

#[tauri::command]
pub fn save_preset(preset: presets::Preset) -> Result<(), String> {
    if preset.name.trim().is_empty() {
        return Err("preset name is empty".into());
    }
    let pack = find_pack(&preset.model);
    presets::save_preset(&preset, pack.as_ref()).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn delete_preset(name: String) -> Result<(), String> {
    presets::delete_preset(&name).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Serialize)]
pub struct Capabilities {
    pub pack: Option<models::PackInfo>,
    pub kv: Vec<String>,
    pub ple_io: bool,
    pub max_running: bool,
    pub efforts: Option<Vec<&'static str>>,
    pub params: Vec<params::ParamDto>,
    pub supported: bool,
    pub compatibility_warnings: Vec<String>,
}

fn kind_of(k: params::Kind) -> (&'static str, Vec<&'static str>) {
    match k {
        params::Kind::Bool => ("bool", vec![]),
        params::Kind::Int => ("int", vec![]),
        params::Kind::Float => ("float", vec![]),
        params::Kind::Text => ("text", vec![]),
        params::Kind::Choice(c) => ("choice", c.to_vec()),
        params::Kind::Kv => ("kv", vec![]),
        params::Kind::Effort => ("effort", vec![]),
    }
}

fn capabilities_for_pack(pack: Option<models::PackInfo>) -> Capabilities {
    let arch = pack.as_ref().and_then(|p| p.arch.clone());
    let protocol = pack.as_ref().and_then(|p| p.chat_protocol.clone());
    let vision = pack.as_ref().is_some_and(|p| p.vision);
    let caps = models::caps(arch.as_deref());
    let manifest = engine::capability_manifest_for(&presets::basalt_dir());
    let supported = manifest.architecture_supported(arch.as_deref());
    let compatibility_warnings = if supported {
        Vec::new()
    } else {
        vec![format!(
            "The installed Basalt engine does not include the {} architecture.",
            arch.as_deref().unwrap_or("unknown")
        )]
    };
    let mut params: Vec<params::ParamDto> = params::PARAMS
        .iter()
        .filter(|d| {
            d.applies(arch.as_deref(), protocol.as_deref(), vision)
                && manifest.supports(d.key, arch.as_deref())
        })
        .map(|d| {
            let (kind, choices) = kind_of(d.kind);
            params::ParamDto {
                key: d.key.to_string(),
                label: d.label.to_string(),
                group: d.group.to_string(),
                kind: kind.to_string(),
                choices: choices.into_iter().map(str::to_string).collect(),
                scope: match d.scope {
                    params::Scope::Model => "model",
                    params::Scope::Engine => "engine",
                }
                .to_string(),
                default: d.default_value(),
                always: d.always,
                dynamic: false,
            }
        })
        .collect();
    params.extend(crate::schema::params_for(
        &presets::basalt_dir(),
        arch.as_deref(),
        vision,
        &manifest,
    ));
    Capabilities {
        pack,
        kv: manifest.kv_choices(arch.as_deref(), caps.kv),
        ple_io: caps.ple_io && manifest.supports("ple-io", arch.as_deref()),
        max_running: caps.max_running && manifest.supports("max-running", arch.as_deref()),
        efforts: manifest
            .supports("reasoning-effort", arch.as_deref())
            .then(|| models::efforts(arch.as_deref(), protocol.as_deref()))
            .flatten()
            .map(|e| e.to_vec()),
        params,
        supported,
        compatibility_warnings,
    }
}

#[tauri::command]
pub fn get_capabilities(model: Option<String>, pack: Option<models::PackInfo>) -> Capabilities {
    // The form already has the scanned pack. Reusing it avoids reading every
    // model's metadata again just to build the advanced parameter fields.
    capabilities_for_pack(pack.or_else(|| model.as_deref().and_then(find_pack)))
}

#[tauri::command]
pub fn build_preview(preset: presets::Preset) -> serde_json::Value {
    let pack = find_pack(&preset.model);
    server::build_config_for_engine(&preset, pack.as_ref(), &presets::basalt_dir())
}

/// Parse the JSON editor back into a preset (port of the old `apply_json`).
/// Known keys go to `extra`, unknown ones stay verbatim in raw_model/raw_engine.
#[tauri::command]
pub fn apply_json(text: String) -> Result<presets::Preset, String> {
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("not valid JSON: {e}"))?;
    let root = value.as_object().ok_or("top level is not an object")?;
    let mut p = presets::Preset::default();
    if let Some(model) = root
        .get("models")
        .and_then(|m| m.as_array())
        .and_then(|m| m.first())
        .and_then(|m| m.as_object())
    {
        if let Some(alias) = model.get("alias").and_then(|v| v.as_str()) {
            p.alias = alias.to_string();
        }
        if let Some(path) = model.get("model").and_then(|v| v.as_str()) {
            p.model = path
                .strip_prefix("../models/")
                .unwrap_or(path)
                .rsplit('/')
                .next()
                .unwrap_or(path)
                .to_string();
        }
        if let Some(n) = model.get("max-context").and_then(|v| v.as_u64()) {
            p.max_context = n;
        }
        if let Some(n) = model.get("max-running").and_then(|v| v.as_u64()) {
            p.max_running = u32::try_from(n).map_err(|_| "max-running is out of range")?;
        }
        for (k, v) in model {
            match k.as_str() {
                "alias" | "model" | "max-context" | "max-running" => {}
                _ if params::by_key(k).is_some() => {
                    p.extra
                        .insert(k.clone(), presets::normalize_extra_value(k, v.clone()));
                }
                _ => {
                    p.raw_model.insert(k.clone(), v.clone());
                }
            }
        }
    }
    if let Some(engine) = root.get("engine").and_then(|e| e.as_object()) {
        for (k, v) in engine {
            if params::by_key(k).is_some() {
                p.extra
                    .insert(k.clone(), presets::normalize_extra_value(k, v.clone()));
            } else {
                p.raw_engine.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(server) = root.get("server").and_then(|s| s.as_object()) {
        for (key, value) in server {
            if key != "port" {
                p.raw_server.insert(key.clone(), value.clone());
            }
        }
    }
    if let Some(port) = root
        .get("server")
        .and_then(|s| s.as_object())
        .and_then(|s| s.get("port"))
        .and_then(|v| v.as_u64())
    {
        p.port = u16::try_from(port).map_err(|_| "server port is out of range")?;
    }
    Ok(p)
}

#[tauri::command]
pub fn drain_logs(state: tauri::State<AppState>) -> Result<Vec<String>, String> {
    let mut b = crate::sync::lock(&state.log_buf)?;
    Ok(b.drain(..).collect())
}

#[tauri::command]
pub fn get_progress(state: tauri::State<AppState>) -> Result<Option<(String, f32)>, String> {
    Ok(crate::sync::lock(&state.progress)?.clone())
}

#[derive(Serialize)]
pub struct Status {
    pub running: bool,
    pub pid: Option<u32>,
    pub port: Option<u16>,
    pub installed_version: String,
    pub last_error: Option<String>,
}

#[tauri::command]
pub fn get_status(state: tauri::State<AppState>) -> Result<Status, String> {
    refresh_child(&state)?;
    let child = crate::sync::lock(&state.child)?;
    Ok(Status {
        running: child.is_some(),
        pid: child.as_ref().map(|c| c.id()),
        port: *crate::sync::lock(&state.port)?,
        installed_version: installed_version_from_state()?,
        last_error: crate::sync::lock(&state.server_error)?.clone(),
    })
}

async fn install_basalt_release(
    log_buf: install::LogBuf,
    progress: release::Progress,
    target: release::ReleaseTarget,
) -> Result<String, String> {
    let _clear_progress = ClearProgressOnDrop(&progress);
    if !release::validate_release_target(&target) {
        return Err("invalid Basalt release target".into());
    }
    let tag = target.tag.clone();
    let url = target.url.clone();
    let expected_sha256 = target.sha256.clone();
    let environment = target.environment;
    // Every fork gets its own engine folder and .venv. The legacy basalt/
    // folder is never overwritten by a different architecture.
    let dir = presets::basalt_dir_for(target.variant);
    // First thing, before Python / downloading / unpacking: `basalt serve`
    // needs cuBLAS 13, so install the CUDA Toolkit now, not at first serve.
    // Best-effort: a missing cuBLAS must not abort the engine install itself.
    *crate::sync::lock(&progress)? = Some(("installing CUDA Toolkit 13 (cuBLAS)...".into(), 5.0));
    let cuda_dir = dir.clone();
    let cuda_log = log_buf.clone();
    let cuda_progress = progress.clone();
    let cuda = tokio::task::spawn_blocking(move || {
        crate::cuda::ensure_toolkit(&cuda_dir, cuda_log, Some(&cuda_progress))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    if let Err(error) = cuda {
        install::push_line(&log_buf, format!("CUDA 13 cuBLAS not installed: {error}"));
    }
    *crate::sync::lock(&progress)? = Some(("installing portable Python...".into(), 50.0));
    let runtime_dir = dir.clone();
    let runtime_log = log_buf.clone();
    tokio::task::spawn_blocking(move || install::ensure_runtime(&runtime_dir, runtime_log))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let client = reqwest::Client::new();
    install::push_line(&log_buf, format!("installing basalt {tag}..."));
    *crate::sync::lock(&progress)? = Some(("downloading engine...".into(), 55.0));
    let temp_dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let tmp = temp_dir.path().join("basalt.zip");
    release::download(&client, &url, &tmp, &progress)
        .await
        .map_err(|e| e.to_string())?;
    let checksum_file = tmp.clone();
    tokio::task::spawn_blocking(move || release::verify_sha256(&checksum_file, &expected_sha256))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    *crate::sync::lock(&progress)? = Some(("unpacking engine...".into(), 85.0));
    let dir2 = dir.clone();
    let log_buf2 = log_buf.clone();
    tokio::task::spawn_blocking(move || install::extract_release(&tmp, &dir2, log_buf2))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    *crate::sync::lock(&progress)? = Some(("setting up isolated environment...".into(), 95.0));
    let dir3 = dir.clone();
    tokio::task::spawn_blocking(move || {
        install::ensure_venv_with_kind(&dir3, environment, log_buf)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    release::save_state(&release::state_for_target(&target)).map_err(|error| error.to_string())?;
    record_engine_install(&target);
    invalidate_engine_cache();
    *crate::sync::lock(&progress)? = None;
    Ok(tag)
}

async fn select_detected_basalt_target(
    client: &reqwest::Client,
) -> Result<release::ReleaseTarget, String> {
    let directory = presets::basalt_dir();
    let gpus = tokio::task::spawn_blocking(move || engine::detect_gpus(&directory))
        .await
        .map_err(|error| error.to_string())?;
    let variant = gpus
        .first()
        .map(|gpu| gpu.architecture)
        .filter(|variant| *variant != engine::EngineVariant::Unknown)
        .unwrap_or(engine::EngineVariant::Blackwell);
    let source = release::source_for_variant(variant);
    match release::latest_release_for(client, source, variant, "").await {
        Ok(Some(target)) => Ok(target),
        Ok(None) if variant == engine::EngineVariant::Blackwell => Ok(release::pinned_target()),
        Ok(None) => Err(format!(
            "No compatible Windows {} engine release was found.",
            variant.label()
        )),
        Err(_) if variant == engine::EngineVariant::Blackwell => Ok(release::pinned_target()),
        Err(error) => Err(error),
    }
}

/// Download and prepare Basalt for the mandatory first-run setup dialog.
/// The dialog stays open until this command finishes or reports an error.
#[tauri::command]
pub async fn setup_basalt(state: tauri::State<'_, AppState>) -> Result<String, String> {
    refresh_child(&state)?;
    if crate::sync::lock(&state.child)?.is_some() {
        return Err("stop the server before installing Basalt".into());
    }
    // Very beginning of setup: install the CUDA Toolkit before checking
    // whether an engine is already there, so a machine with an engine but
    // no Toolkit (e.g. a friend's) gets cuBLAS before first serve too.
    let cuda_dir = presets::basalt_dir();
    let cuda_log = state.log_buf.clone();
    let cuda =
        tokio::task::spawn_blocking(move || crate::cuda::ensure_toolkit(&cuda_dir, cuda_log, None))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));
    if let Err(error) = cuda {
        install::push_line(
            &state.log_buf,
            format!("CUDA 13 cuBLAS not installed: {error}"),
        );
    }
    if basalt_ready() {
        let info = refresh_engine_info(&state)?;
        if info.compatible || info.gpu_architecture == engine::EngineVariant::Unknown {
            return Ok(info.version);
        }
    }
    let client = reqwest::Client::new();
    let target = select_detected_basalt_target(&client).await?;
    let tag = install_basalt_release(state.log_buf.clone(), state.progress.clone(), target).await?;
    refresh_engine_info(&state)?;
    install::push_line(&state.log_buf, format!("basalt {tag} ready"));
    Ok(tag)
}

/// Newer Basalt release than the installed one, if any. Network
/// errors propagate so the caller can retry silently later.
#[tauri::command]
pub async fn check_for_basalt_update() -> Result<Option<release::UpdateInfo>, String> {
    let saved = release::load_state().map_err(|error| error.to_string())?;
    let installed = if saved.basalt_version.is_empty() {
        release::BASALT_VERSION.to_string()
    } else {
        saved.basalt_version.clone()
    };
    let repository = if saved.basalt_repo.is_empty() {
        "jesdga95/basalt".to_string()
    } else {
        saved.basalt_repo.clone()
    };
    let Some(source) = release::source_for_repository(&repository) else {
        return Ok(None);
    };
    let variant = engine::adapter_for_repository(&repository)
        .map(|adapter| adapter.variant())
        .unwrap_or(engine::EngineVariant::Blackwell);
    let client = reqwest::Client::new();
    release::latest_release_for(&client, source, variant, &installed).await
}

/// Download, unpack and install a Basalt release, replacing the
/// managed install in place. The server must be stopped first.
/// Progress flows through the shared progress handle (see
/// `get_progress`); on success the frontend restarts the app.
#[tauri::command]
pub async fn apply_basalt_update(
    tag: String,
    url: String,
    repository: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    refresh_child(&state)?;
    if crate::sync::lock(&state.child)?.is_some() {
        return Err("stop the server before updating Basalt".into());
    }
    let repository = repository
        .or_else(|| {
            release::load_state()
                .ok()
                .map(|state| state.basalt_repo)
                .filter(|repository| !repository.is_empty())
        })
        .unwrap_or_else(|| "jesdga95/basalt".to_string());
    let source = release::source_for_repository(&repository)
        .ok_or_else(|| "unknown Basalt engine repository".to_string())?;
    let variant = engine::adapter_for_repository(&repository)
        .map(|adapter| adapter.variant())
        .unwrap_or(engine::EngineVariant::Blackwell);
    let client = reqwest::Client::new();
    // Re-fetch trusted metadata; the webview cannot choose the checksum.
    let trusted = release::release_by_tag_for_source(&client, source, variant, &tag).await?;
    if trusted.url != url {
        return Err("update URL does not match the trusted release asset".into());
    }
    install_basalt_release(state.log_buf.clone(), state.progress.clone(), trusted).await?;
    refresh_engine_info(&state)?;
    Ok(())
}

#[tauri::command]
pub fn set_window_title(app: tauri::AppHandle, title: String) {
    if let Some(window) = app.get_window("main") {
        let _ = window.set_title(&title);
    }
}

/// Restart the app so it picks up a freshly installed Basalt.
#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) {
    app.restart();
}

async fn ensure_engine_ready(state: &AppState) -> Result<(), String> {
    let needs_install = if !basalt_ready() {
        true
    } else {
        let info = refresh_engine_info(state)?;
        info.gpu_architecture != engine::EngineVariant::Unknown && !info.compatible
    };
    if needs_install {
        install::push_line(
            &state.log_buf,
            "basalt not installed for this GPU - installing it first...".into(),
        );
        let client = reqwest::Client::new();
        let target = select_detected_basalt_target(&client).await?;
        let tag =
            install_basalt_release(state.log_buf.clone(), state.progress.clone(), target).await?;
        refresh_engine_info(state)?;
        install::push_line(&state.log_buf, format!("basalt {tag} ready"));
    }
    Ok(())
}

fn launch_server(state: &AppState, config: &Path, port: u16, label: &str) -> Result<u32, String> {
    let dir = presets::basalt_dir();
    let mut child =
        server::start(&dir, config, state.log_buf.clone()).map_err(|e| e.to_string())?;
    // Catch immediate configuration and executable failures before reporting
    // a successful start to the frontend.
    std::thread::sleep(std::time::Duration::from_millis(250));
    if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
        let detail = install::tail(&state.log_buf, 12);
        let detail = if detail.trim().is_empty() {
            "no error output".to_string()
        } else {
            detail
        };
        let error = format!("Basalt failed to start ({status}): {detail}");
        *crate::sync::lock(&state.server_error)? = Some(error.clone());
        return Err(error);
    }
    let pid = child.id();
    *crate::sync::lock(&state.child)? = Some(child);
    *crate::sync::lock(&state.port)? = Some(port);
    install::push_line(&state.log_buf, format!("started {label} (pid {pid})"));
    Ok(pid)
}

/// Lower `max_context` (halving) until the engine's own --gpu-plan says
/// the pack fits, instead of launching and dying with "0 MiB available".
/// A pack whose weights alone exceed free VRAM (e.g. a 17 GB NVFP4 pack on
/// an 8 GB card) is reported plainly, since no context size fixes that.
fn fit_context_to_gpu(mut preset: presets::Preset) -> Result<presets::Preset, String> {
    loop {
        let plan = crate::diagnostics::run_gpu_plan(preset.clone());
        let Ok(plan) = plan else {
            return Ok(preset); // plan unavailable: serve with the preset as-is
        };
        let Some(memory) = plan.json.as_ref().and_then(|json| json.get("memory")) else {
            return Ok(preset);
        };
        let verdict = memory.get("verdict").and_then(|v| v.as_str()).unwrap_or("");
        if verdict != "no" {
            return Ok(preset);
        }
        let why = memory
            .get("why")
            .and_then(|v| v.as_str())
            .unwrap_or("does not fit in device memory");
        if preset.max_context <= 8192 {
            // Experts offload to system RAM, so only a weights-only
            // shortfall is fatal at low context; otherwise serve at
            // 4096 and let the RAM tier take the rest.
            if why.to_lowercase().contains("weights") {
                return Err(format!(
                    "GPU does not have enough VRAM for {} ({why}). Pick a smaller model, or close other GPU apps and try again.",
                    preset.model
                ));
            }
            preset.max_context = 4096;
            return Ok(preset);
        }
        preset.max_context = (preset.max_context / 2).max(4096);
    }
}

#[tauri::command]
pub async fn start_server(
    preset: presets::Preset,
    state: tauri::State<'_, AppState>,
) -> Result<u32, String> {
    refresh_child(&state)?;
    if crate::sync::lock(&state.child)?.is_some() {
        return Err("already running".into());
    }
    if !crate::validation::valid_basalt_path(&preset.model) {
        return Err("no valid model pack selected".into());
    }
    let pack = find_pack(&preset.model);
    let Some(pack) = pack else {
        return Err("model pack not found".into());
    };
    ensure_engine_ready(&state).await?;
    *crate::sync::lock(&state.server_error)? = None;
    // A 3080 (Ampere) served by the Blackwell fallback engine reports
    // 0 MiB available at load: fail loudly instead of dying in the engine.
    let info = refresh_engine_info(&state)?;
    if info.gpu_architecture == engine::EngineVariant::Unknown {
        return Err("No NVIDIA GPU was detected (is nvidia-smi on PATH?). Basalt cannot serve without a GPU.".into());
    }
    let preset = fit_context_to_gpu(preset)?;
    let dir = presets::basalt_dir();
    let cfg = server::write_config(&dir, &preset, Some(&pack)).map_err(|e| e.to_string())?;
    let port = if preset.port == 0 { 8080 } else { preset.port };
    launch_server(&state, &cfg, port, &preset.alias)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exited_server_records_a_reason() {
        let state = AppState::default();
        let mut child = if cfg!(windows) {
            std::process::Command::new("cmd")
                .args(["/C", "exit 1"])
                .spawn()
                .unwrap()
        } else {
            std::process::Command::new("sh")
                .args(["-c", "exit 1"])
                .spawn()
                .unwrap()
        };
        child.wait().unwrap();
        *crate::sync::lock(&state.child).unwrap() = Some(child);

        refresh_child(&state).unwrap();
        let error = crate::sync::lock(&state.server_error)
            .unwrap()
            .clone()
            .unwrap();
        assert!(error.contains("Basalt server exited unexpectedly"));
        assert!(state.child.lock().unwrap().is_none());
    }

    #[test]
    fn get_capabilities_reports_kv_per_arch() {
        if !presets::models_dir().is_dir() {
            return;
        }
        let q = get_capabilities(Some("Qwen4-35B-A3B-NVFP4.basalt".into()), None);
        assert_eq!(
            q.pack.as_ref().and_then(|p| p.arch.as_deref()),
            Some("qwen4exp")
        );
        assert_eq!(
            q.kv,
            vec!["fp16", "int8", "nvfp4", "k8v4", "k8v5"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        );
        let m = get_capabilities(Some("Mistral-5-Nano-Preview-MXFP4.basalt".into()), None);
        assert_eq!(m.kv, vec!["fp8".to_string(), "int8".to_string()]);
        let c = get_capabilities(Some("Muse-Glimmer-1.5-30B-NVFP4.basalt".into()), None);
        assert_eq!(
            c.kv,
            vec!["fp16", "fp8", "int8", "nvfp4"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        );
        // Unknown / missing pack: safe fp16-only fallback.
        let u = get_capabilities(Some("no-such-pack.basalt".into()), None);
        assert_eq!(u.kv, vec!["fp16".to_string()]);
    }

    #[test]
    fn get_capabilities_uses_supplied_pack_without_rescanning() {
        let pack = models::PackInfo {
            file: "not-on-disk.basalt".into(),
            arch: Some("mistral5".into()),
            vision: true,
            chat_protocol: None,
        };
        let caps = get_capabilities(Some("missing.basalt".into()), Some(pack));
        assert_eq!(
            caps.pack.as_ref().map(|p| p.file.as_str()),
            Some("not-on-disk.basalt")
        );
        assert_eq!(caps.kv, vec!["fp8".to_string(), "int8".to_string()]);
    }
}

/// Show the basalt stats page (http://127.0.0.1:<port>/) as a child webview
/// over the main content area. An iframe would be blocked: the page sends
/// `frame-ancestors http(s)://localhost:* …`, which the Tauri webview
/// origin is not. A child webview is a top-level browsing context, so the
/// CSP does not apply. The frontend supplies the rect of the content area
/// (logical px, window-relative) and re-calls on resize / sidebar toggle;
/// re-calling with a new port navigates the existing webview.
// Async on purpose: `add_child` dispatches to the main thread and blocks
// on the result, which deadlocks from a synchronous command.
#[tauri::command]
pub async fn set_stats_webview(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    port: u16,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let result = set_stats_webview_inner(&app, port, x, y, width, height).await;
    if let Err(e) = &result {
        install::push_line(&state.log_buf, format!("stats webview failed: {e}"));
    }
    result
}

async fn set_stats_webview_inner(
    app: &tauri::AppHandle,
    port: u16,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{port}/");
    let parsed = url.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    if let Some(webview) = app.get_webview("stats") {
        let _ = webview.set_position(LogicalPosition::new(x, y));
        let _ = webview.set_size(LogicalSize::new(width, height));
        // Only reload when the port (hence URL) actually changed; a plain
        // resize must not throw away the stats page's state.
        if webview.url().ok().as_ref().map(|u| u.as_str()) != Some(parsed.as_str()) {
            let _ = webview.navigate(parsed);
        }
        return Ok(());
    }
    let Some(main) = app.get_window("main") else {
        return Err("main window not found".into());
    };
    let added = main.add_child(
        tauri::WebviewBuilder::new("stats", WebviewUrl::External(parsed)),
        LogicalPosition::new(x, y),
        LogicalSize::new(width, height),
    );
    if let Err(e) = added {
        // A parallel call may have created the webview just before this
        // one; retry the reposition instead of erroring.
        if e.to_string().contains("already exists") {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if let Some(webview) = app.get_webview("stats") {
                let _ = webview.set_position(LogicalPosition::new(x, y));
                let _ = webview.set_size(LogicalSize::new(width, height));
                return Ok(());
            }
        }
        return Err(e.to_string());
    }
    Ok(())
}

/// Aggregated dashboard figures from the running basalt server's own
/// endpoints. Best effort per source: a missing field degrades to None,
/// a dead server returns `running: false`.
#[derive(serde::Serialize)]
pub struct DashboardStats {
    pub running: bool,
    pub model: Option<String>,
    pub engine: Option<String>,
    pub uptime_s: Option<u64>,
    pub loaded: bool,
    pub requests: u64,
    pub decode_tokens: u64,
    pub prefill_tokens: u64,
    pub reused_tokens: u64,
    pub written_tokens: u64,
    pub cache_hit_pct: Option<f64>,
    pub avg_decode_tok_s: Option<f64>,
    pub best_decode_tok_s: Option<f64>,
    pub best_prefill_tok_s: Option<f64>,
    pub gpu_name: Option<String>,
    pub gpu_util: Option<u64>,
    pub gpu_temp: Option<u64>,
    pub gpu_power: Option<f64>,
    pub gpu_mem_used: Option<u64>,
    pub gpu_mem_total: Option<u64>,
    pub cpu_pct: Option<f64>,
    pub ram_used: Option<u64>,
    pub ram_total: Option<u64>,
    pub slots_active: Option<u64>,
    pub slots_total: Option<u64>,
    pub context_max: Option<u64>,
    pub kv_used: Option<u64>,
    pub last_request_tokens: Option<u64>,
    /// Live decode rate from the last finished request / current slot.
    pub live_decode_tok_s: Option<f64>,
    /// Live prefill rate (mean over recent prompts).
    pub live_prefill_tok_s: Option<f64>,
}

fn num(v: &serde_json::Value, path: &[&str]) -> Option<f64> {
    let mut cur = v;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_f64()
}
fn num_u(v: &serde_json::Value, path: &[&str]) -> Option<u64> {
    num(v, path).map(|n| n as u64)
}

#[tauri::command]
pub async fn dashboard_stats(port: u16) -> DashboardStats {
    let empty = DashboardStats {
        running: false,
        model: None,
        engine: None,
        uptime_s: None,
        loaded: false,
        requests: 0,
        decode_tokens: 0,
        prefill_tokens: 0,
        reused_tokens: 0,
        written_tokens: 0,
        cache_hit_pct: None,
        avg_decode_tok_s: None,
        best_decode_tok_s: None,
        best_prefill_tok_s: None,
        gpu_name: None,
        gpu_util: None,
        gpu_temp: None,
        gpu_power: None,
        gpu_mem_used: None,
        gpu_mem_total: None,
        cpu_pct: None,
        ram_used: None,
        ram_total: None,
        slots_active: None,
        slots_total: None,
        context_max: None,
        kv_used: None,
        last_request_tokens: None,
        live_decode_tok_s: None,
        live_prefill_tok_s: None,
    };
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(2500))
        .build()
        .unwrap_or_default();
    async fn fetch(client: &reqwest::Client, port: u16, path: &str) -> Option<serde_json::Value> {
        client
            .get(format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json::<serde_json::Value>()
            .await
            .ok()
    }
    let (metrics, status, monitor) = tokio::join!(
        fetch(&client, port, "/metrics"),
        fetch(&client, port, "/v1/status"),
        fetch(&client, port, "/api/monitor"),
    );
    let Some(metrics) = metrics else {
        return empty;
    };
    let totals = metrics.get("totals");
    let decode_ms = totals
        .and_then(|t| t.get("decode_ms"))
        .and_then(|v| v.as_f64());
    let decode_tokens = metrics
        .get("gaps")
        .and_then(|g| g.get("decode_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let prompt = num_u(&metrics, &["totals", "prompt"]).unwrap_or(0);
    let reused = num_u(&metrics, &["totals", "reused"]).unwrap_or(0);
    let gpu = metrics
        .get("hardware")
        .and_then(|h| h.get("gpus"))
        .and_then(|g| g.as_array())
        .and_then(|a| a.first());
    let gpu_static = metrics
        .get("hardware_static")
        .and_then(|h| h.get("gpus"))
        .and_then(|g| g.as_array())
        .and_then(|a| a.first());
    let last_tokens = monitor
        .as_ref()
        .and_then(|m| m.get("requests"))
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .and_then(|first| num_u(first, &["usage", "total_tokens"]));
    let result = DashboardStats {
        running: true,
        model: status
            .as_ref()
            .and_then(|s| s.get("model"))
            .and_then(|v| v.as_str())
            .map(str::to_string),
        engine: status
            .as_ref()
            .and_then(|s| s.get("engine"))
            .and_then(|v| v.as_str())
            .map(str::to_string),
        uptime_s: status.as_ref().and_then(|s| num_u(s, &["uptime_s"])),
        loaded: status
            .as_ref()
            .and_then(|s| s.get("loaded"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        requests: num_u(&metrics, &["totals", "requests"]).unwrap_or(0),
        decode_tokens,
        prefill_tokens: prompt,
        reused_tokens: reused,
        written_tokens: num_u(&metrics, &["totals", "written"]).unwrap_or(0),
        cache_hit_pct: if prompt > 0 {
            Some(reused as f64 / prompt as f64 * 100.0)
        } else {
            None
        },
        avg_decode_tok_s: decode_ms
            .filter(|ms| *ms > 0.0)
            .map(|ms| decode_tokens as f64 / (ms / 1000.0)),
        best_decode_tok_s: num(&metrics, &["best", "decode", "tok_s"]),
        best_prefill_tok_s: num(&metrics, &["best", "prefill", "tok_s"]),
        gpu_name: gpu_static
            .and_then(|g| g.get("name"))
            .and_then(|v| v.as_str())
            .map(str::to_string),
        gpu_util: gpu.and_then(|g| num_u(g, &["util"])),
        gpu_temp: gpu.and_then(|g| num_u(g, &["temp"])),
        gpu_power: gpu.and_then(|g| num(g, &["power"])),
        gpu_mem_used: gpu.and_then(|g| num_u(g, &["mem_used"])),
        gpu_mem_total: gpu.and_then(|g| num_u(g, &["mem_total"])),
        cpu_pct: num(&metrics, &["hardware", "cpu"]),
        ram_used: num_u(&metrics, &["hardware", "ram_used"]),
        ram_total: num_u(&metrics, &["hardware", "ram_total"]),
        slots_active: num_u(&metrics, &["live", "slots", "active"]),
        slots_total: num_u(&metrics, &["live", "slots", "total"]),
        context_max: status
            .as_ref()
            .and_then(|s| num_u(s, &["cache_max_tokens"])),
        kv_used: num_u(&metrics, &["live", "kv", "used_tokens"]),
        last_request_tokens: last_tokens,
        live_decode_tok_s: num(&metrics, &["live", "tok_s"]),
        live_prefill_tok_s: num(&metrics, &["live", "prefill_tok_s_mean"]),
    };
    record_snapshot(&result);
    result
}

/// Record a throttled telemetry snapshot while the server is running.
fn record_snapshot(s: &DashboardStats) {
    if !s.running {
        return;
    }
    if let Ok(conn) = crate::db::open() {
        if let Err(error) = crate::db::snapshot_insert(
            &conn,
            &crate::db::StatsSnapshot {
                decode_delta: 0,
                ts: crate::db::now_unix(),
                requests: s.requests,
                decode_tokens: s.decode_tokens,
                prefill_tokens: s.prefill_tokens,
                decode_tok_s: s.live_decode_tok_s,
                prefill_tok_s: s.live_prefill_tok_s,
                gpu_util: s.gpu_util,
                gpu_temp: s.gpu_temp,
                gpu_mem_used: s.gpu_mem_used,
                ram_used: s.ram_used,
                cpu_pct: s.cpu_pct,
            },
        ) {
            eprintln!("could not record stats snapshot: {error}");
        }
    }
}

#[tauri::command]
pub fn close_stats_webview(app: tauri::AppHandle) {
    if let Some(webview) = app.get_webview("stats") {
        let _ = webview.close();
    }
}

/// Whether the basalt server answers on `port` yet. The server takes a
/// few seconds to warm up after Start; the frontend polls this every 2 s
/// and only raises the stats webview once it responds. Done here, not via
/// `fetch`, because the stats page sends no CORS headers.
#[tauri::command]
pub async fn stats_ready(port: u16) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(1500))
        .build()
    else {
        return false;
    };
    client
        .get(format!("http://127.0.0.1:{port}/"))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn stop_child(state: &AppState) -> Result<(), String> {
    refresh_child(state)?;
    let mut guard = crate::sync::lock(&state.child)?;
    let Some(child) = guard.as_mut() else {
        *crate::sync::lock(&state.port)? = None;
        return Ok(());
    };
    let pid = child.id();
    if child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if let Err(e) = server::stop(pid) {
            // taskkill can report failure after the process has already
            // exited. Give the child a short grace period before deciding
            // that the stop actually failed.
            let exited = child.try_wait().map_err(|e| e.to_string())?.is_some()
                || child
                    .wait_timeout(std::time::Duration::from_millis(750))
                    .map_err(|e| e.to_string())?
                    .is_some();
            if !exited {
                return Err(e.to_string());
            }
        }
    }
    child.wait().map_err(|e| e.to_string())?;
    *guard = None;
    *crate::sync::lock(&state.port)? = None;
    *crate::sync::lock(&state.server_error)? = None;
    install::push_line(&state.log_buf, format!("stopped (pid {pid})"));
    Ok(())
}

#[tauri::command]
pub fn stop_server(state: tauri::State<AppState>) -> Result<(), String> {
    stop_child(&state)
}
