use crate::install::{spawn_logged, LogBuf};
use crate::{
    engine, models, params,
    presets::{self, Preset},
};
use std::path::{Path, PathBuf};
use std::process::Child;

/// Build the basalt serve config for a preset. Only parameters the selected
/// pack's architecture/dialect takes are written (see `params::ParamDef::applies`),
/// and only values that differ from the parameter's default, so the engine's
/// own defaults apply elsewhere. Unknown keys the user typed into the JSON
/// editor are merged verbatim last.
pub fn build_config(p: &Preset, pack: Option<&models::PackInfo>) -> serde_json::Value {
    build_config_with_manifest(
        p,
        pack,
        &engine::CapabilityManifest::default(),
        &presets::basalt_dir(),
    )
}

pub fn build_config_for_engine(
    p: &Preset,
    pack: Option<&models::PackInfo>,
    basalt_dir: &Path,
) -> serde_json::Value {
    let manifest = engine::capability_manifest_for(basalt_dir);
    build_config_with_manifest(p, pack, &manifest, basalt_dir)
}

fn build_config_with_manifest(
    p: &Preset,
    pack: Option<&models::PackInfo>,
    manifest: &engine::CapabilityManifest,
    basalt_dir: &Path,
) -> serde_json::Value {
    let arch = pack.and_then(|p| p.arch.as_deref());
    let protocol = pack.and_then(|p| p.chat_protocol.as_deref());
    let vision = pack.is_some_and(|p| p.vision);
    let caps = models::caps(arch);
    let kv_choices = manifest.kv_choices(arch, caps.kv);
    let value = |key: &str| p.extra.get(key).cloned();

    let mut model = serde_json::Map::new();
    model.insert("alias".into(), serde_json::json!(p.alias));
    // serve runs with cwd = basalt_dir, and packs live in <root>/models.
    // The old hard-coded "../models/" only worked for the legacy
    // <root>/basalt layout; engines live one level deeper
    // (<root>/engines/<variant>), so it resolved to engines/models/.
    model.insert(
        "model".into(),
        serde_json::json!(model_path_for(basalt_dir, &p.model)),
    );
    model.insert("max-context".into(), serde_json::json!(p.max_context));
    if caps.max_running && manifest.supports("max-running", arch) {
        model.insert("max-running".into(), serde_json::json!(p.max_running));
    }
    // kv: always written when the arch takes it, defaulting to its first format.
    if !kv_choices.is_empty() && manifest.supports("kv", arch) {
        let kv = value("kv").and_then(|v| v.as_str().map(str::to_string));
        let kv = kv
            .filter(|k| kv_choices.contains(k))
            .or_else(|| kv_choices.first().cloned())
            .unwrap_or_else(|| caps.default_kv().to_string());
        model.insert("kv".into(), serde_json::json!(kv));
    }
    // reasoning-effort: "auto" (or no effort levels) omits it, template decides.
    if manifest.supports("reasoning-effort", arch) && models::efforts(arch, protocol).is_some() {
        if let Some(effort) = value("reasoning-effort").and_then(|v| v.as_str().map(str::to_string))
        {
            if effort != "auto" {
                model.insert("reasoning-effort".into(), serde_json::json!(effort));
            }
        }
    }

    // vision is a model-entry setting (flags.toml scope `entry`), written
    // into models[0]; only packs with a projector take it. true/"dynamic"/
    // "cpu"/a GPU number = dynamic, false/"off" = off.
    if vision && manifest.supports("vision", arch) {
        model.insert(
            "vision".into(),
            serde_json::json!(if vision_off(value("vision")) {
                "off"
            } else {
                "dynamic"
            }),
        );
    }

    let mut engine = serde_json::Map::new();
    // ple-io: a switch; true/"ram" = the n-gram table in RAM, false/"direct"
    // = engine default.
    if caps.ple_io && manifest.supports("ple-io", arch) && ple_io_on(value("ple-io")) {
        engine.insert("ple-io".into(), serde_json::json!("ram"));
    }
    // vram-reserve-mib left unset: each model keeps its own spare.

    for (key, v) in &p.extra {
        let Some(def) = params::by_key(key) else {
            continue;
        };
        if matches!(def.key, "kv" | "ple-io" | "vision" | "reasoning-effort") {
            continue; // handled above
        }
        if !def.applies(arch, protocol, vision)
            || !manifest.supports(def.key, arch)
            || *v == def.default_value()
        {
            continue;
        }
        match def.scope {
            params::Scope::Model => {
                model.insert(def.key.into(), v.clone());
            }
            params::Scope::Engine => {
                engine.insert(def.key.into(), v.clone());
            }
        }
    }
    for (k, v) in &p.raw_model {
        model.insert(k.clone(), v.clone());
    }
    for (k, v) in &p.raw_engine {
        engine.insert(k.clone(), v.clone());
    }

    let mut server = serde_json::Map::new();
    for (key, value) in &p.raw_server {
        server.insert(key.clone(), value.clone());
    }
    server.insert("host".into(), serde_json::json!("127.0.0.1"));
    server.insert("port".into(), serde_json::json!(p.port));
    server.insert(
        "allowed-host".into(),
        serde_json::json!(["host.docker.internal"]),
    );
    serde_json::json!({
        "version": 2,
        "models": [serde_json::Value::Object(model)],
        "engine": serde_json::Value::Object(engine),
        "server": serde_json::Value::Object(server),
    })
}

fn ple_io_on(v: Option<serde_json::Value>) -> bool {
    match v {
        Some(serde_json::Value::Bool(b)) => b,
        Some(serde_json::Value::String(s)) => s == "ram",
        _ => false,
    }
}

fn vision_off(v: Option<serde_json::Value>) -> bool {
    match v {
        Some(serde_json::Value::Bool(b)) => !b,
        Some(serde_json::Value::String(s)) => s == "off",
        _ => false,
    }
}

/// Relative path from `basalt_dir` (the cwd `basalt serve` runs in) to
/// the pack, using forward slashes like the rest of the config. E.g.
/// `<root>/basalt` -> `../models/<pack>`, `<root>/engines/ampere` ->
/// `../../models/<pack>`.
pub fn model_path_for(basalt_dir: &Path, model: &str) -> String {
    format!(
        "{}/{}",
        relative_dir(basalt_dir, &presets::models_dir()),
        model
    )
}

/// `from` -> `to` as a relative directory path ("../.." style), or "."
/// when both are the same directory.
fn relative_dir(from: &Path, to: &Path) -> String {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = from[common..].iter().map(|_| "..".to_string()).collect();
    parts.extend(
        to[common..]
            .iter()
            .map(|component| component.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// Write the built config into the basalt folder (see `build_config`).
pub fn write_config(
    basalt_dir: &Path,
    p: &Preset,
    pack: Option<&models::PackInfo>,
) -> std::io::Result<PathBuf> {
    let path = basalt_dir.join("station_config.json");
    let config = build_config_for_engine(p, pack, basalt_dir);
    std::fs::write(&path, serde_json::to_string_pretty(&config)?)?;
    Ok(path)
}

pub fn start(basalt_dir: &Path, cfg: &Path, buf: LogBuf) -> std::io::Result<Child> {
    let exe = basalt_dir.join("bin").join("basalt.exe");
    if !exe.exists() {
        return Err(std::io::Error::other(format!(
            "not found: {}",
            exe.display()
        )));
    }
    let args: Vec<String> = vec!["serve".into(), "--config".into(), cfg.display().to_string()];
    let mut child = spawn_logged(&exe.to_string_lossy(), &args, Some(basalt_dir), buf)?;
    // basalt writes its logs to the pipes; nothing else to do here.
    let _ = child.stdout.take();
    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset() -> Preset {
        let mut extra = serde_json::Map::new();
        extra.insert("ple-io".into(), serde_json::json!(true));
        extra.insert("vision".into(), serde_json::json!(true));
        // false != default (true): must be written, unlike `true` itself
        extra.insert("resident-experts".into(), serde_json::json!(false));
        extra.insert("kv".into(), serde_json::json!("nvfp4"));
        extra.insert("reasoning-effort".into(), serde_json::json!("xhigh"));
        extra.insert("spec".into(), serde_json::json!(16));
        extra.insert("conversation-cache-mib".into(), serde_json::json!(123));
        extra.insert("temperature".into(), serde_json::json!(1.0)); // == default: omitted
        Preset {
            extra,
            ..Preset::default()
        }
    }

    fn pack(arch: Option<&str>, vision: bool) -> models::PackInfo {
        models::PackInfo {
            file: "test.basalt".into(),
            arch: arch.map(str::to_string),
            vision,
            chat_protocol: None,
        }
    }

    fn write_for(arch: Option<&str>, vision: bool) -> serde_json::Value {
        let dir = std::env::temp_dir().join(format!("basalt-studio-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = write_config(&dir, &preset(), Some(&pack(arch, vision))).unwrap();
        let cfg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        cfg
    }

    #[test]
    fn model_path_goes_up_from_engine_dir_to_models() {
        let root = presets::repo_root();
        // Legacy layout: one level below the root.
        assert_eq!(
            model_path_for(&root.join("basalt"), "pack.basalt"),
            "../models/pack.basalt"
        );
        // engines/<variant> layout: two levels below the root. This used
        // to produce "../models/..." -> engines/models/, file not found.
        assert_eq!(
            model_path_for(&root.join("engines").join("ampere"), "pack.basalt"),
            "../../models/pack.basalt"
        );
        assert_eq!(
            model_path_for(
                &root.join("engines").join("blackwell"),
                "nested/pack.basalt"
            ),
            "../../models/nested/pack.basalt"
        );
    }

    #[test]
    fn config_only_writes_flags_the_arch_takes() {
        // qwen4exp: everything applies (engine flags live in `engine`)
        let q = write_for(Some("qwen4exp"), true);
        assert_eq!(q["server"]["host"], "127.0.0.1");
        assert_eq!(q["engine"]["ple-io"], "ram");
        assert_eq!(q["models"][0]["kv"], "nvfp4");
        assert_eq!(q["models"][0]["reasoning-effort"], "xhigh");
        assert_eq!(q["engine"]["spec"], 16);
        assert_eq!(q["models"][0]["vision"], "dynamic");
        assert!(q["engine"].get("vision").is_none());
        assert_eq!(q["engine"]["resident-experts"], false);
        assert_eq!(q["engine"]["conversation-cache-mib"], 123);
        assert!(q["models"][0].get("temperature").is_none()); // at default
                                                              // mistral5: no ple-io, no resident-experts; nvfp4 is not a Mistral
                                                              // KV format (falls back to fp8), but it does have a vision tower
        let m = write_for(Some("mistral5"), true);
        assert!(m["engine"].get("ple-io").is_none());
        assert_eq!(m["models"][0]["kv"], "fp8");
        assert_eq!(m["models"][0]["vision"], "dynamic");
        assert!(m["engine"].get("resident-experts").is_none());
        // glm5next: no kv, no max-running
        let g = write_for(Some("glm5next"), false);
        assert!(g["models"][0].get("kv").is_none());
        assert!(g["models"][0].get("max-running").is_none());
    }

    #[test]
    fn no_pack_defaults_to_fp16_and_no_vision() {
        let mut p = preset();
        p.extra.remove("kv");
        let cfg = build_config(&p, None);
        assert_eq!(cfg["models"][0]["kv"], "fp16");
        assert!(cfg["models"][0].get("vision").is_none());
        assert_eq!(cfg["models"][0]["model"], "../models/");
        assert_eq!(cfg["version"], 2);
    }

    #[test]
    fn vision_off_and_auto_effort_are_omitted_or_off() {
        let mut p = preset();
        p.extra.insert("vision".into(), serde_json::json!(false));
        p.extra
            .insert("reasoning-effort".into(), serde_json::json!("auto"));
        let cfg = build_config(&p, Some(&pack(Some("qwen4exp"), true)));
        assert_eq!(cfg["models"][0]["vision"], "off");
        assert!(cfg["models"][0].get("reasoning-effort").is_none());
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;
    use crate::presets::preset_from_basalt_config;

    #[test]
    fn imported_basalt_config_round_trips() {
        // The user's hand-written v2 config: it used to be dropped by
        // load_presets, so the app regenerated defaults instead.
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
        let cfg = build_config(
            &p,
            Some(&models::PackInfo {
                file: "Muse-Glimmer-1.5-30B-NVFP4.basalt".into(),
                arch: Some("museglimmer".into()),
                vision: true,
                chat_protocol: None,
            }),
        );
        assert_eq!(cfg["models"][0]["max-running"], 4);
        assert_eq!(cfg["models"][0]["kv"], "nvfp4");
        assert_eq!(cfg["models"][0]["vision"], "dynamic");
        assert!(cfg["engine"].get("vision").is_none());
    }
}

pub fn stop(pid: u32) -> std::io::Result<()> {
    let args: Vec<String> = vec!["/PID".into(), pid.to_string(), "/T".into(), "/F".into()];
    let mut cmd = std::process::Command::new("taskkill");
    cmd.args(&args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let status = cmd
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "taskkill exited with {status}"
        )));
    }
    Ok(())
}
