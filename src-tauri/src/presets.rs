use crate::{params, validation};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static REPO_ROOT_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// Set the runtime data root for a packaged app. The environment variable
/// still takes precedence, which is useful for portable installations.
pub(crate) fn set_repo_root(root: PathBuf) {
    let _ = REPO_ROOT_OVERRIDE.set(root);
}

/// First ancestor of `exe` that looks like a source checkout. `models/` is
/// runtime data and is intentionally absent from a clean clone, so use the
/// source directories instead. `target/` lives inside `src-tauri/`, so walk
/// upwards rather than assuming a fixed number of `..` steps.
pub(crate) fn find_repo_root(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|a| a.join("frontend").is_dir() && a.join("src-tauri").is_dir())
        .map(Path::to_path_buf)
}

/// Directory containing a packaged executable. Installed apps keep their
/// writable runtime data beside the app rather than in an identifier-based
/// app-data directory.
pub(crate) fn install_root(exe: &Path) -> Option<PathBuf> {
    exe.parent().map(Path::to_path_buf)
}

/// Runtime data root. When running from target/<profile>/ we walk up to the
/// repo, so the app works both via cargo run and as a standalone exe.
pub fn repo_root() -> PathBuf {
    if let Ok(root) = std::env::var("BASALT_STUDIO_ROOT") {
        if !root.is_empty() {
            return PathBuf::from(root);
        }
    }
    if let Some(root) = REPO_ROOT_OVERRIDE.get() {
        return root.clone();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = find_repo_root(&exe) {
            return root;
        }
    }
    // CARGO_MANIFEST_DIR is <repo>/src-tauri; the data dirs live in <repo>.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf())
}

pub fn configs_dir() -> PathBuf {
    repo_root().join("configs")
}

/// Each fork has its own engine and Python environment. The active directory
/// is selected from studio-state.json; older single-folder installs remain
/// readable through the legacy `basalt` fallback.
pub fn basalt_dir_for(variant: crate::engine::EngineVariant) -> PathBuf {
    repo_root().join("engines").join(variant.as_str())
}

pub fn basalt_dir() -> PathBuf {
    let root = repo_root();
    if let Ok(text) = std::fs::read_to_string(root.join("studio-state.json")) {
        if let Ok(state) = serde_json::from_str::<serde_json::Value>(&text) {
            let variant = state
                .get("basalt_variant")
                .and_then(serde_json::Value::as_str)
                .map(crate::engine::EngineVariant::from_name)
                .or_else(|| {
                    state
                        .get("basalt_version")
                        .and_then(serde_json::Value::as_str)
                        .map(crate::engine::EngineVariant::from_tag)
                });
            if let Some(variant) = variant {
                let candidate = root.join("engines").join(variant.as_str());
                if candidate.join("bin").join("basalt.exe").is_file() {
                    return candidate;
                }
            }
        }
    }
    root.join("basalt")
}

/// Packs live in <repo>/models, placed there manually.
pub fn models_dir() -> PathBuf {
    repo_root().join("models")
}

pub fn state_file() -> PathBuf {
    repo_root().join("studio-state.json")
}

/// One option set: everything needed to write a basalt serve config.
/// The main form fields are typed; every other exposed parameter lives in
/// `extra` (keyed by config key, see `params::PARAMS`), and keys the user
/// typed into the JSON editor that are not in the table are kept verbatim
/// in `raw_model` / `raw_engine` / `raw_server`.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Preset {
    pub name: String,
    pub alias: String,
    /// Pack file name inside <basalt>/models
    pub model: String,
    pub port: u16,
    pub max_context: u64,
    pub max_running: u32,
    #[serde(default)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub raw_model: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub raw_engine: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub raw_server: serde_json::Map<String, serde_json::Value>,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            name: "new".into(),
            alias: "qwen4".into(),
            model: String::new(),
            port: 8080,
            max_context: 1048576,
            max_running: 1,
            extra: serde_json::Map::new(),
            raw_model: serde_json::Map::new(),
            raw_engine: serde_json::Map::new(),
            raw_server: serde_json::Map::new(),
        }
    }
}

/// Normalize the string spellings of the two switch-like flags into the
/// booleans `Preset::extra` stores: `ple-io` `"ram"`/`"direct"` and
/// `vision` `"off"`/`"dynamic"`/`"cpu"`/a GPU number. Anything else
/// passes through untouched.
pub fn normalize_extra_value(key: &str, value: Value) -> Value {
    match key {
        "ple-io" => match value {
            Value::String(s) if s == "ram" => Value::Bool(true),
            Value::String(s) if s == "direct" => Value::Bool(false),
            other => other,
        },
        "vision" => match value {
            Value::String(s) if s == "off" => Value::Bool(false),
            Value::String(_) => Value::Bool(true),
            other => other,
        },
        _ => value,
    }
}

fn import_section(
    obj: &serde_json::Map<String, Value>,
    extra: &mut serde_json::Map<String, Value>,
    raw: &mut serde_json::Map<String, Value>,
) {
    for (k, v) in obj {
        if matches!(
            k.as_str(),
            "alias" | "model" | "max-context" | "max-running"
        ) {
            continue;
        }
        let v = normalize_extra_value(k, v.clone());
        if params::by_key(k).is_some() {
            extra.insert(k.clone(), v);
        } else {
            raw.insert(k.clone(), v);
        }
    }
}

/// Build a station preset from a basalt v2 serve config (the format
/// `basalt serve --config` reads), as found in `configs/`. Returns `None`
/// when `text` is not such a config: no `models` array, or no `model`.
/// The preset name is the file stem.
pub fn preset_from_basalt_config(name: &str, text: &str) -> Option<Preset> {
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    let entry = root.get("models")?.as_array()?.first()?.as_object()?;
    let model_path = entry.get("model")?.as_str()?;
    let model = model_path
        .strip_prefix("../models/")
        .or_else(|| model_path.strip_prefix("models/"))
        .unwrap_or_else(|| model_path.rsplit('/').next().unwrap_or(model_path))
        .to_string();
    let mut extra = serde_json::Map::new();
    let mut raw_model = serde_json::Map::new();
    import_section(entry, &mut extra, &mut raw_model);
    let mut raw_engine = serde_json::Map::new();
    if let Some(engine) = root.get("engine").and_then(|e| e.as_object()) {
        import_section(engine, &mut extra, &mut raw_engine);
    }
    let mut raw_server = serde_json::Map::new();
    if let Some(server) = root.get("server").and_then(|s| s.as_object()) {
        for (key, value) in server {
            if key != "port" {
                raw_server.insert(key.clone(), value.clone());
            }
        }
    }
    Some(Preset {
        name: name.to_string(),
        alias: entry
            .get("alias")
            .and_then(|v| v.as_str())
            .unwrap_or(name)
            .to_string(),
        model,
        port: match root
            .get("server")
            .and_then(|s| s.get("port"))
            .and_then(|v| v.as_u64())
        {
            Some(port) => u16::try_from(port).ok()?,
            None => 8080,
        },
        max_context: entry
            .get("max-context")
            .and_then(|v| v.as_u64())
            .unwrap_or(1_048_576),
        max_running: match entry.get("max-running").and_then(|v| v.as_u64()) {
            Some(max_running) => u32::try_from(max_running).ok()?,
            None => 1,
        },
        extra,
        raw_model,
        raw_engine,
        raw_server,
    })
}

fn usable_preset(preset: &Preset) -> bool {
    validation::valid_preset_name(&preset.name) && validation::valid_basalt_path(&preset.model)
}

#[derive(Debug, Clone, Serialize)]
pub struct PresetLoadIssue {
    pub file: String,
    pub error: String,
}

pub fn load_presets() -> Vec<Preset> {
    load_presets_with_issues().0
}

/// Load presets and retain non-fatal file errors for startup diagnostics.
pub fn load_presets_with_issues() -> (Vec<Preset>, Vec<PresetLoadIssue>) {
    load_presets_from_dir(&configs_dir())
}

fn load_presets_from_dir(dir: &Path) -> (Vec<Preset>, Vec<PresetLoadIssue>) {
    let mut out = Vec::new();
    let mut issues = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (out, issues);
        }
        Err(error) => {
            issues.push(PresetLoadIssue {
                file: dir.display().to_string(),
                error: error.to_string(),
            });
            return (out, issues);
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        // `<name>.totals.json` holds request counts, not a preset.
        if path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().contains(".totals"))
        {
            continue;
        }
        let file = path.display().to_string();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                issues.push(PresetLoadIssue {
                    file,
                    error: error.to_string(),
                });
                continue;
            }
        };
        match serde_json::from_str::<Preset>(&text) {
            Ok(p) if usable_preset(&p) => out.push(p),
            Ok(_) => issues.push(PresetLoadIssue {
                file,
                error: "preset name or model path is invalid".into(),
            }),
            Err(error) => {
                let imported = path.file_stem().and_then(|s| s.to_str()).and_then(|name| {
                    // A basalt v2 config dropped in configs/ imports as a preset.
                    preset_from_basalt_config(name, &text)
                });
                if let Some(p) = imported.filter(usable_preset) {
                    out.push(p);
                } else {
                    issues.push(PresetLoadIssue {
                        file,
                        error: error.to_string(),
                    });
                }
            }
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    (out, issues)
}

fn preset_json(p: &Preset, pack: Option<&crate::models::PackInfo>) -> std::io::Result<String> {
    serde_json::to_string_pretty(&crate::server::build_config(p, pack))
        .map_err(std::io::Error::other)
}

pub fn save_preset(p: &Preset, pack: Option<&crate::models::PackInfo>) -> std::io::Result<()> {
    if !validation::valid_preset_name(&p.name) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "preset name must be a single safe file name",
        ));
    }
    if !validation::valid_basalt_path(&p.model) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "model must be a safe .basalt path",
        ));
    }
    let dir = configs_dir();
    fs::create_dir_all(&dir)?;
    let json = preset_json(p, pack)?;
    fs::write(dir.join(format!("{}.json", p.name)), json)
}

pub fn delete_preset(name: &str) -> std::io::Result<()> {
    if !validation::valid_preset_name(name) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "preset name must be a single safe file name",
        ));
    }
    fs::remove_file(configs_dir().join(format!("{}.json", name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_reports_invalid_config_files() {
        let temp = tempfile::tempdir().unwrap();
        let valid = Preset {
            name: "valid".into(),
            model: "model.basalt".into(),
            ..Preset::default()
        };
        fs::write(
            temp.path().join("valid.json"),
            serde_json::to_vec(&valid).unwrap(),
        )
        .unwrap();
        fs::write(temp.path().join("broken.json"), b"{not json").unwrap();

        let (presets, issues) = load_presets_from_dir(temp.path());
        assert_eq!(presets.len(), 1);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].file.ends_with("broken.json"));
    }

    #[test]
    fn imports_a_basalt_v2_config() {
        let text = r#"{
            "version": 2,
            "models": [{
                "model": "../models/Muse-Glimmer-1.5-30B-NVFP4.basalt",
                "alias": "mistral",
                "kv": "nvfp4",
                "max-context": 1048576,
                "max-running": 4,
                "vision": "dynamic"
            }],
            "server": { "port": 8080 }
        }"#;
        let p = preset_from_basalt_config("MuseNVFP4", text).expect("imports");
        assert_eq!(p.name, "MuseNVFP4");
        assert_eq!(p.alias, "mistral");
        assert_eq!(p.model, "Muse-Glimmer-1.5-30B-NVFP4.basalt");
        assert_eq!(p.max_running, 4);
        assert_eq!(p.extra["kv"], serde_json::json!("nvfp4"));
        assert_eq!(p.extra["vision"], serde_json::json!(true));
        assert!(p.raw_model.is_empty());
    }

    #[test]
    fn imports_engine_and_normalizes_switch_spellings() {
        let text = r#"{
            "version": 2,
            "models": [{ "model": "Qwen4-35B-A3B-NVFP4.basalt" }],
            "engine": { "ple-io": "ram", "vision": "off", "spec": 16, "custom": 1 }
        }"#;
        let p = preset_from_basalt_config("qwen", text).expect("imports");
        assert_eq!(p.extra["ple-io"], serde_json::json!(true));
        assert_eq!(p.extra["vision"], serde_json::json!(false));
        assert_eq!(p.extra["spec"], serde_json::json!(16));
        assert_eq!(p.raw_engine["custom"], serde_json::json!(1));
    }

    #[test]
    fn saves_basalt_v2_config() {
        let preset = Preset {
            name: "test".into(),
            model: "test.basalt".into(),
            ..Preset::default()
        };
        let pack = crate::models::PackInfo {
            file: "test.basalt".into(),
            arch: Some("qwen4exp".into()),
            vision: true,
            chat_protocol: None,
        };
        let json = preset_json(&preset, Some(&pack)).expect("serializes");
        let value: Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(value["version"], 2);
        assert_eq!(value["models"][0]["model"], "../models/test.basalt");
        assert!(value.get("name").is_none());
        assert!(value.get("extra").is_none());
        let imported = preset_from_basalt_config("test", &json).expect("imports v2");
        assert_eq!(imported.model, "test.basalt");
    }

    #[test]
    fn rejects_non_configs() {
        assert!(preset_from_basalt_config("x", "{\"since\": 1}").is_none());
        assert!(preset_from_basalt_config("x", "{\"models\": []}").is_none());
    }
}
#[cfg(test)]
mod repo_root_tests {
    use super::*;

    #[test]
    fn source_root_detection_does_not_require_runtime_models() {
        let root =
            std::env::temp_dir().join(format!("basalt-studio-root-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("frontend")).unwrap();
        fs::create_dir_all(root.join("src-tauri/target/release")).unwrap();
        let exe = root.join("src-tauri/target/release/basalt-studio.exe");

        // models/ is gitignored runtime data and may not exist in CI.
        assert_eq!(find_repo_root(&exe), Some(root.clone()));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn install_root_uses_the_executable_directory() {
        let root = std::env::temp_dir().join("Basalt Studio");
        let exe = root.join("basalt-studio.exe");
        assert_eq!(install_root(&exe), Some(root));
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn scan_cached_reuses_first_scan() {
        let dir =
            std::env::temp_dir().join(format!("basalt-studio-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("one.basalt"), []).unwrap();
        fs::write(dir.join("two.basalt"), []).unwrap();

        let first = crate::models::scan_cached(&dir, true);
        assert_eq!(first.len(), 2);
        // Removing the inputs proves the second call used the cache rather
        // than rescanning the directory.
        fs::remove_file(dir.join("one.basalt")).unwrap();
        fs::remove_file(dir.join("two.basalt")).unwrap();
        let second = crate::models::scan_cached(&dir, false);
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod import_default_tests {
    use super::*;

    #[test]
    fn import_uses_defaults_for_missing_fields() {
        let text = r#"{"models": [{"model": "Some-Model.basalt"}]}"#;
        let p = preset_from_basalt_config("some", text).expect("imports");
        assert_eq!(p.alias, "some");
        assert_eq!(p.model, "Some-Model.basalt");
        assert_eq!(p.port, 8080);
        assert_eq!(p.max_context, 1_048_576);
        assert_eq!(p.max_running, 1);
        assert!(p.extra.is_empty() && p.raw_model.is_empty());
    }

    #[test]
    fn import_strips_models_prefix_and_splits_unknown_keys() {
        let text = r#"{"models": [{"model": "models/X.basalt", "kv": "fp8", "custom-flag": 3}], "server": {"port": 9000}}"#;
        let p = preset_from_basalt_config("x", text).expect("imports");
        assert_eq!(p.model, "X.basalt");
        assert_eq!(p.port, 9000);
        assert_eq!(p.extra["kv"], serde_json::json!("fp8"));
        assert_eq!(p.raw_model["custom-flag"], serde_json::json!(3));
    }
}
