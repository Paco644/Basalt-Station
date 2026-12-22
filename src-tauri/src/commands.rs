//! Tauri command layer over the (previously GPUI-coupled) core modules.
//! All behaviour mirrors the old `StationView`: presets are JSON files in
//! `configs/`, packs are scanned from `models/`, the config is built by
//! `server::build_config`, logs flow through `install::LogBuf` and the
//! first Start installs the pinned release when `basalt.exe` is missing.

use crate::{install, models, params, presets, release, server};
use serde::Serialize;
use std::process::Child;
use std::sync::{Arc, Mutex};
use tauri::{LogicalPosition, LogicalSize, Manager, WebviewUrl};

pub struct AppState {
    pub child: Mutex<Option<Child>>,
    pub log_buf: install::LogBuf,
    pub progress: release::Progress,
    pub downloads:
        std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, crate::hf::DownloadJob>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            child: Mutex::new(None),
            log_buf: install::new_log_buf(),
            progress: Arc::new(Mutex::new(None)),
            downloads: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        }
    }
}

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

fn find_pack(file: &str) -> Option<models::PackInfo> {
    models::scan_cached(&presets::models_dir(), false)
        .into_iter()
        .find(|p| p.file == file)
}

fn installed_version() -> Result<String, String> {
    Ok(release::load_state()
        .map_err(|error| error.to_string())?
        .basalt_version)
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
            install::push_line(
                &state.log_buf,
                format!("server exited on its own ({status})"),
            );
            *guard = None;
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
    pub packs: Vec<models::PackInfo>,
    pub installed_version: String,
    pub running: bool,
    /// Where `packs` was scanned from (shown when the list is empty).
    pub models_dir: String,
    pub configs_dir: String,
    pub basalt_dir: String,
    pub db_path: String,
}

#[tauri::command]
pub fn get_initial_state(state: tauri::State<AppState>) -> Result<InitialState, String> {
    refresh_child(&state)?;
    Ok(InitialState {
        presets: presets::load_presets(),
        packs: models::scan_cached(&presets::models_dir(), false),
        installed_version: installed_version()?,
        running: crate::sync::lock(&state.child)?.is_some(),
        models_dir: presets::models_dir().display().to_string(),
        configs_dir: presets::configs_dir().display().to_string(),
        basalt_dir: presets::basalt_dir().display().to_string(),
        db_path: crate::db::db_path().display().to_string(),
    })
}

#[tauri::command]
pub fn scan_models(force: Option<bool>) -> Vec<models::PackInfo> {
    models::scan_cached(&presets::models_dir(), force.unwrap_or(false))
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

/// One applicable parameter, flattened for the frontend.
#[derive(Serialize)]
pub struct ParamDto {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    /// "bool" | "int" | "float" | "text" | "choice" | "kv" | "effort"
    pub kind: &'static str,
    pub choices: Vec<&'static str>,
    /// "model" | "engine"
    pub scope: &'static str,
    pub default: serde_json::Value,
    pub always: bool,
}

#[derive(Serialize)]
pub struct Capabilities {
    pub pack: Option<models::PackInfo>,
    pub kv: Vec<&'static str>,
    pub ple_io: bool,
    pub max_running: bool,
    pub efforts: Option<Vec<&'static str>>,
    pub params: Vec<ParamDto>,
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

#[tauri::command]
pub fn get_capabilities(model: Option<String>) -> Capabilities {
    let pack = model.as_deref().and_then(find_pack);
    let arch = pack.as_ref().and_then(|p| p.arch.clone());
    let protocol = pack.as_ref().and_then(|p| p.chat_protocol.clone());
    let vision = pack.as_ref().is_some_and(|p| p.vision);
    let caps = models::caps(arch.as_deref());
    let params = params::PARAMS
        .iter()
        .filter(|d| d.applies(arch.as_deref(), protocol.as_deref(), vision))
        .map(|d| {
            let (kind, choices) = kind_of(d.kind);
            ParamDto {
                key: d.key,
                label: d.label,
                group: d.group,
                kind,
                choices,
                scope: match d.scope {
                    params::Scope::Model => "model",
                    params::Scope::Engine => "engine",
                },
                default: d.default_value(),
                always: d.always,
            }
        })
        .collect();
    Capabilities {
        pack,
        kv: caps.kv.to_vec(),
        ple_io: caps.ple_io,
        max_running: caps.max_running,
        efforts: models::efforts(arch.as_deref(), protocol.as_deref()).map(|e| e.to_vec()),
        params,
    }
}

#[tauri::command]
pub fn build_preview(preset: presets::Preset) -> serde_json::Value {
    let pack = find_pack(&preset.model);
    server::build_config(&preset, pack.as_ref())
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
    pub installed_version: String,
}

#[tauri::command]
pub fn get_status(state: tauri::State<AppState>) -> Result<Status, String> {
    refresh_child(&state)?;
    let child = crate::sync::lock(&state.child)?;
    Ok(Status {
        running: child.is_some(),
        pid: child.as_ref().map(|c| c.id()),
        installed_version: installed_version()?,
    })
}

async fn install_basalt(
    log_buf: install::LogBuf,
    progress: release::Progress,
) -> Result<String, String> {
    let _clear_progress = ClearProgressOnDrop(&progress);
    let dir = presets::basalt_dir();
    let client = reqwest::Client::new();
    // First Start is pinned for reproducibility. Newer releases are offered
    // separately through the explicit update flow.
    let (tag, url) = release::release_download();
    if !release::validate_update_target(&tag, &url) {
        return Err("invalid Basalt release target".into());
    }
    install::push_line(&log_buf, format!("installing basalt {tag}..."));
    *crate::sync::lock(&progress)? = Some(("preparing...".into(), 0.0));
    let temp_dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let tmp = temp_dir.path().join("basalt.zip");
    release::download(&client, &url, &tmp, &progress)
        .await
        .map_err(|e| e.to_string())?;
    let checksum_file = tmp.clone();
    let expected_sha256 = release::BASALT_VERSION_SHA256.to_string();
    tokio::task::spawn_blocking(move || release::verify_sha256(&checksum_file, &expected_sha256))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let dir2 = dir.clone();
    let log_buf2 = log_buf.clone();
    tokio::task::spawn_blocking(move || install::extract_release(&tmp, &dir2, log_buf2))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let dir3 = dir.clone();
    tokio::task::spawn_blocking(move || install::ensure_venv(&dir3, log_buf))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    release::save_state(&release::State {
        basalt_version: tag.clone(),
    })
    .map_err(|error| error.to_string())?;
    *crate::sync::lock(&progress)? = None;
    Ok(tag)
}

/// Newer Basalt release than the installed one, if any. Network
/// errors propagate so the caller can retry silently later.
#[tauri::command]
pub async fn check_for_basalt_update() -> Result<Option<release::UpdateInfo>, String> {
    let installed = installed_version()?;
    let installed = if installed.is_empty() {
        release::BASALT_VERSION.to_string()
    } else {
        installed
    };
    let client = reqwest::Client::new();
    release::latest_release(&client, &installed).await
}

/// Download, unpack and install a Basalt release, replacing the
/// managed install in place. The server must be stopped first.
/// Progress flows through the shared progress handle (see
/// `get_progress`); on success the frontend restarts the app.
#[tauri::command]
pub async fn apply_basalt_update(
    tag: String,
    url: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    refresh_child(&state)?;
    if crate::sync::lock(&state.child)?.is_some() {
        return Err("stop the server before updating Basalt".into());
    }
    if !release::validate_update_target(&tag, &url) {
        return Err("invalid update target".into());
    }
    let _clear_progress = ClearProgressOnDrop(&state.progress);
    let dir = presets::basalt_dir();
    let temp_dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let tmp = temp_dir.path().join("basalt.zip");
    let client = reqwest::Client::new();
    // Re-fetch the release metadata in the backend. A compromised or
    // malicious webview cannot choose a different archive checksum.
    let trusted = release::release_by_tag(&client, &tag).await?;
    if trusted.url.as_str() != url.as_str() {
        return Err("update URL does not match the trusted release asset".into());
    }
    let expected_sha256 = trusted.sha256;
    *crate::sync::lock(&state.progress)? = Some(("downloading update...".into(), 0.0));
    release::download(&client, &url, &tmp, &state.progress)
        .await
        .map_err(|e| e.to_string())?;
    let checksum_file = tmp.clone();
    tokio::task::spawn_blocking(move || release::verify_sha256(&checksum_file, &expected_sha256))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    *crate::sync::lock(&state.progress)? = Some(("unpacking and replacing files...".into(), 85.0));
    let dir2 = dir.clone();
    let log_buf = state.log_buf.clone();
    tokio::task::spawn_blocking(move || install::extract_release(&tmp, &dir2, log_buf))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    *crate::sync::lock(&state.progress)? = Some(("setting up environment...".into(), 95.0));
    let dir3 = dir.clone();
    let log_buf = state.log_buf.clone();
    tokio::task::spawn_blocking(move || install::ensure_venv(&dir3, log_buf))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    release::save_state(&release::State {
        basalt_version: tag.clone(),
    })
    .map_err(|error| error.to_string())?;
    *crate::sync::lock(&state.progress)? = None;
    Ok(())
}

/// Restart the app so it picks up a freshly installed Basalt.
#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) {
    app.restart();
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
    let dir = presets::basalt_dir();
    if !dir.join("bin").join("basalt.exe").exists() {
        install::push_line(
            &state.log_buf,
            "basalt not installed yet - installing it first...".into(),
        );
        let tag = install_basalt(state.log_buf.clone(), state.progress.clone()).await?;
        install::push_line(&state.log_buf, format!("basalt {tag} ready"));
    }
    let cfg = server::write_config(&dir, &preset, Some(&pack)).map_err(|e| e.to_string())?;
    let child = server::start(&dir, &cfg, state.log_buf.clone()).map_err(|e| e.to_string())?;
    let pid = child.id();
    *crate::sync::lock(&state.child)? = Some(child);
    install::push_line(
        &state.log_buf,
        format!("started {} (pid {pid})", preset.alias),
    );
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_capabilities_reports_kv_per_arch() {
        if !presets::models_dir().is_dir() {
            return;
        }
        let q = get_capabilities(Some("Qwen4-35B-A3B-NVFP4.basalt".into()));
        assert_eq!(
            q.pack.as_ref().and_then(|p| p.arch.as_deref()),
            Some("qwen4exp")
        );
        assert_eq!(q.kv, vec!["fp16", "int8", "nvfp4", "k8v4", "k8v5"]);
        let m = get_capabilities(Some("Mistral-5-Nano-Preview-MXFP4.basalt".into()));
        assert_eq!(m.kv, vec!["fp8", "int8"]);
        let c = get_capabilities(Some("Muse-Glimmer-1.5-30B-NVFP4.basalt".into()));
        assert_eq!(c.kv, vec!["fp16", "fp8", "int8", "nvfp4"]);
        // Unknown / missing pack: safe fp16-only fallback.
        let u = get_capabilities(Some("no-such-pack.basalt".into()));
        assert_eq!(u.kv, vec!["fp16"]);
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

#[tauri::command]
pub fn stop_server(state: tauri::State<AppState>) -> Result<(), String> {
    refresh_child(&state)?;
    let mut guard = crate::sync::lock(&state.child)?;
    let Some(child) = guard.as_mut() else {
        return Ok(());
    };
    let pid = child.id();
    if child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if let Err(e) = server::stop(pid) {
            // taskkill can report failure after the process has already
            // exited. Only keep the child in the state if it is still alive.
            if child.try_wait().map_err(|e| e.to_string())?.is_none() {
                return Err(e.to_string());
            }
        }
    }
    child.wait().map_err(|e| e.to_string())?;
    *guard = None;
    install::push_line(&state.log_buf, format!("stopped (pid {pid})"));
    Ok(())
}
