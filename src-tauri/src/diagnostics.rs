use crate::{commands, engine, install, models, params, presets, runner, server, validation};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize)]
pub struct DiagnosticResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub json: Option<Value>,
}

fn diagnostic(output: runner::CaptureOutput) -> DiagnosticResult {
    let json = serde_json::from_str(output.stdout.trim())
        .ok()
        .or_else(|| serde_json::from_str(output.stderr.trim()).ok());
    DiagnosticResult {
        code: output.code,
        stdout: output.stdout,
        stderr: output.stderr,
        json,
    }
}

fn unique(name: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{name}-{nanos}.json")
}

fn write_config(preset: &presets::Preset, name: &str) -> Result<PathBuf, String> {
    let basalt_dir = presets::basalt_dir();
    let pack = commands::find_pack(&preset.model).ok_or("model pack not found")?;
    let config = server::build_config_for_engine(preset, Some(&pack), &basalt_dir);
    let path = basalt_dir.join(unique(name));
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&config).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    Ok(path)
}

fn engine_path(name: &str) -> Result<PathBuf, String> {
    let path = runner::engine(&presets::basalt_dir(), name);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!(
            "install the Basalt engine with {name} support first"
        ))
    }
}

#[tauri::command]
pub fn run_doctor(preset: Option<presets::Preset>) -> Result<DiagnosticResult, String> {
    let executable = engine_path("basalt")?;
    let basalt_dir = presets::basalt_dir();
    let mut args = vec!["doctor".to_string(), "--json".to_string()];
    let config_path = if let Some(preset) = preset {
        let path = write_config(&preset, "doctor")?;
        args.push("--config".into());
        args.push(path.display().to_string());
        Some(path)
    } else {
        None
    };
    args.push("--models-dir".into());
    args.push(presets::models_dir().display().to_string());
    let result =
        runner::capture(&executable, &args, &basalt_dir).map_err(|error| error.to_string());
    if let Some(path) = config_path {
        let _ = std::fs::remove_file(path);
    }
    result.map(diagnostic)
}

#[tauri::command]
pub fn run_config_check(preset: presets::Preset) -> Result<DiagnosticResult, String> {
    let executable = engine_path("basalt")?;
    let basalt_dir = presets::basalt_dir();
    let config_path = write_config(&preset, "config-check")?;
    let args = vec![
        "config".to_string(),
        "check".to_string(),
        config_path.display().to_string(),
        "--json".to_string(),
    ];
    let result =
        runner::capture(&executable, &args, &basalt_dir).map_err(|error| error.to_string());
    let _ = std::fs::remove_file(config_path);
    result.map(diagnostic)
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Array(values) => values.iter().map(value_text).collect::<Vec<_>>().join(","),
        _ => String::new(),
    }
}

fn server_only(key: &str) -> bool {
    matches!(
        key,
        "alias"
            | "model"
            | "port"
            | "host"
            | "web-host"
            | "web-port"
            | "api-key"
            | "api-key-file"
            | "allowed-host"
            | "cors-origin"
            | "image-url-host"
            | "image-dir"
            | "image-remote-only"
            | "max-payload-mib"
            | "max-loaded-models"
            | "max-queue"
            | "queue-timeout"
            | "pool-spread"
            | "idle-unload"
            | "idle-sleep"
            | "min-free-vram-mib"
            | "totals-file"
            | "totals-reset"
            | "cost-in"
            | "cost-out"
            | "cost-cache-write"
            | "cost-cache-hit"
            | "health-loading"
            | "debug"
            | "request-lines"
            | "lazy"
            | "open"
            | "mock-engine"
            | "script"
            | "tokenizer"
            | "session-headers"
            | "reasoning-effort"
            | "reasoning-budget-tokens"
            | "reasoning-wrap-up"
            | "thinking-temperature"
            | "thinking-loop-tokens"
            | "thinking-max-codeblocks"
            | "answer-room"
            | "video-max-tokens"
            | "force-call-on-reopen"
            | "min-p"
            | "presence-penalty"
            | "frequency-penalty"
            | "repetition-penalty"
            | "penalty-last-n"
    )
}

fn push_engine_arg(
    args: &mut Vec<String>,
    key: &str,
    value: &Value,
    manifest: &engine::CapabilityManifest,
    arch: Option<&str>,
    vision: bool,
) {
    if server_only(key) || !manifest.supports(key, arch) || !manifest.is_engine_flag(key) {
        return;
    }
    if let Some(scope) = manifest.config_scope(key) {
        if matches!(scope.as_str(), "server" | "command-line") {
            return;
        }
    }
    let Some(definition) = params::by_key(key) else {
        if matches!(value, Value::Null) {
            return;
        }
        args.push(format!("--{key}"));
        args.push(value_text(value));
        return;
    };
    if !definition.applies(arch, None, vision) || *value == definition.default_value() {
        return;
    }
    match key {
        "ple-io" => {
            args.push("--ple-io".into());
            args.push(
                if value.as_bool() == Some(true) {
                    "ram"
                } else {
                    "direct"
                }
                .into(),
            );
        }
        "vision" => {
            args.push("--vision".into());
            args.push(
                if value.as_bool() == Some(false) {
                    "off"
                } else {
                    "dynamic"
                }
                .into(),
            );
        }
        "grammar" => {
            args.push("--grammar".into());
            args.push(
                if value.as_bool() == Some(false) {
                    "off"
                } else {
                    "on"
                }
                .into(),
            );
        }
        _ if definition.kind == params::Kind::Bool => {
            if value.as_bool() == Some(true) {
                args.push(format!("--{key}"));
            }
        }
        _ => {
            args.push(format!("--{key}"));
            args.push(value_text(value));
        }
    }
}

fn gpu_plan_args(preset: &presets::Preset, pack: &models::PackInfo) -> Result<Vec<String>, String> {
    let basalt_dir = presets::basalt_dir();
    let manifest = engine::capability_manifest_for(&basalt_dir);
    let arch = pack.arch.as_deref();
    let mut args = vec![
        "--model".to_string(),
        presets::models_dir()
            .join(&preset.model)
            .display()
            .to_string(),
        "--serve".to_string(),
        "--max-context".to_string(),
        preset.max_context.to_string(),
    ];
    let caps = models::caps(arch);
    if caps.max_running && manifest.supports("max-running", arch) {
        args.push("--max-running".into());
        args.push(preset.max_running.to_string());
    }
    for (key, value) in &preset.extra {
        push_engine_arg(&mut args, key, value, &manifest, arch, pack.vision);
    }
    for (key, value) in &preset.raw_model {
        push_engine_arg(&mut args, key, value, &manifest, arch, pack.vision);
    }
    for (key, value) in &preset.raw_engine {
        push_engine_arg(&mut args, key, value, &manifest, arch, pack.vision);
    }
    args.push("--gpu-plan".into());
    Ok(args)
}

#[tauri::command]
pub fn run_gpu_plan(preset: presets::Preset) -> Result<DiagnosticResult, String> {
    if !validation::valid_basalt_path(&preset.model) {
        return Err("no valid model pack selected".into());
    }
    let pack = commands::find_pack(&preset.model).ok_or("model pack not found")?;
    let executable = engine_path("basalt")?;
    let args = gpu_plan_args(&preset, &pack)?;
    let output = runner::capture(&executable, &args, &presets::basalt_dir())
        .map_err(|error| error.to_string())?;
    Ok(diagnostic(output))
}

/// Run the three engine checks during application initialization. Diagnostics
/// are best effort: a failed check is logged and never prevents Studio from
/// opening or serving a model. Each check gets its own blocking worker so a
/// slow GPU plan cannot delay the other checks.
#[tauri::command]
pub async fn run_startup_diagnostics(
    preset: Option<presets::Preset>,
    state: tauri::State<'_, commands::AppState>,
) -> Result<(), String> {
    let target = preset
        .or_else(|| presets::load_presets().into_iter().next())
        .or_else(|| {
            let pack = models::scan_cached(&presets::models_dir(), false)
                .into_iter()
                .next()?;
            Some(presets::Preset {
                model: pack.file,
                ..Default::default()
            })
        });
    let log_buf = state.log_buf.clone();
    let doctor_target = target.clone();
    let config_target = target.clone().unwrap_or_default();
    let gpu_target = target.unwrap_or_default();

    let doctor = tokio::task::spawn_blocking(move || run_doctor(doctor_target));
    let config = tokio::task::spawn_blocking(move || run_config_check(config_target));
    let gpu = tokio::task::spawn_blocking(move || run_gpu_plan(gpu_target));
    let results = tokio::join!(doctor, config, gpu);
    let checks = [
        ("doctor", results.0),
        ("configuration check", results.1),
        ("GPU plan", results.2),
    ];
    for (name, result) in checks {
        let result = result
            .map_err(|error| error.to_string())
            .and_then(|result| result);
        let message = match result {
            Ok(result) => {
                let output = [result.stdout, result.stderr]
                    .into_iter()
                    .filter(|output| !output.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "startup diagnostic {name} exited with {}: {output}",
                    result.code
                )
            }
            Err(error) => format!("startup diagnostic {name} failed: {error}"),
        };
        install::push_line(&log_buf, message);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_become_command_arguments() {
        assert_eq!(value_text(&json!([0, 1])), "0,1");
        assert_eq!(value_text(&json!(true)), "true");
    }

    #[test]
    fn server_only_keys_are_not_forwarded() {
        assert!(server_only("reasoning-effort"));
        assert!(!server_only("gpu-mode"));
    }

    #[test]
    fn gpu_plan_skips_server_only_sampling_flags() {
        let manifest = crate::engine::CapabilityManifest {
            available: true,
            flags: [
                (
                    "min-p".to_string(),
                    crate::engine::FlagMetadata {
                        scope: Some("entry".into()),
                        section: "server".into(),
                        ..Default::default()
                    },
                ),
                (
                    "gpu".to_string(),
                    crate::engine::FlagMetadata {
                        section: "engine".into(),
                        ..Default::default()
                    },
                ),
            ]
            .into_iter()
            .collect(),
            engine_flags: ["gpu".to_string()].into_iter().collect(),
        };
        let mut args = Vec::new();
        push_engine_arg(&mut args, "min-p", &json!(0.1), &manifest, None, false);
        assert!(args.is_empty());
        push_engine_arg(&mut args, "gpu", &json!("1"), &manifest, None, false);
        assert_eq!(args, vec!["--gpu", "1"]);
    }

    #[test]
    fn gpu_plan_fallback_also_skips_server_sampling() {
        let mut args = Vec::new();
        push_engine_arg(
            &mut args,
            "min-p",
            &json!(0.1),
            &engine::CapabilityManifest::default(),
            None,
            false,
        );
        assert!(args.is_empty());
    }

    #[test]
    fn gpu_plan_omits_model_sampling_from_direct_engine_args() {
        let preset = presets::Preset {
            model: "model.basalt".into(),
            extra: [("min-p".to_string(), json!(0.1))].into_iter().collect(),
            ..Default::default()
        };
        let pack = models::PackInfo {
            file: preset.model.clone(),
            arch: None,
            vision: false,
            chat_protocol: None,
        };
        let args = gpu_plan_args(&preset, &pack).unwrap();
        assert!(!args.iter().any(|arg| arg == "--min-p"));
        assert!(args.windows(2).any(|pair| pair[0] == "--model"));
        assert!(args.iter().any(|arg| arg == "--gpu-plan"));
    }
}
