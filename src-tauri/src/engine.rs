//! Engine adapters and hardware/version detection.
//!
//! Basalt forks share the same station-side server contract, but publish
//! different release repositories, asset names, and Python environments.
//! The adapter keeps those differences out of the rest of the application.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineVariant {
    Blackwell,
    Ada,
    Ampere,
    Unknown,
}

impl EngineVariant {
    pub fn label(self) -> &'static str {
        match self {
            Self::Blackwell => "Blackwell",
            Self::Ada => "Ada",
            Self::Ampere => "Ampere",
            Self::Unknown => "Unknown",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blackwell => "blackwell",
            Self::Ada => "ada",
            Self::Ampere => "ampere",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_name(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "blackwell" => Self::Blackwell,
            "ada" => Self::Ada,
            "ampere" | "ampera" => Self::Ampere,
            "unknown" => Self::Unknown,
            _ => Self::from_tag(value),
        }
    }

    pub fn from_tag(tag: &str) -> Self {
        let tag = tag.trim().to_ascii_lowercase();
        if tag.is_empty() {
            return Self::Unknown;
        }
        if tag.contains("ampere") || tag.contains("sm86") || tag.contains("sm_86") {
            return Self::Ampere;
        }
        if tag.contains("ada")
            || tag.contains("rtx40")
            || tag.contains("sm89")
            || tag.contains("sm_89")
        {
            return Self::Ada;
        }
        Self::Blackwell
    }

    pub fn from_compute_capability(capability: &str) -> Self {
        let digits: String = capability
            .chars()
            .filter(|character| character.is_ascii_digit())
            .collect();
        match digits.as_str() {
            "120" | "121" => Self::Blackwell,
            "89" => Self::Ada,
            "80" | "86" => Self::Ampere,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentKind {
    UvSync,
    Requirements,
}

impl EnvironmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UvSync => "uv_sync",
            Self::Requirements => "requirements",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetPattern {
    /// `basalt-<tag>-windows-x64.zip`, used by upstream and Basalt-Ada.
    Canonical,
    /// A Windows portable ZIP with a fork-specific name.
    #[allow(dead_code)]
    WindowsZip,
}

#[derive(Clone, Copy, Debug)]
pub struct ReleaseSource {
    pub repository: &'static str,
    pub asset_pattern: AssetPattern,
    pub environment: EnvironmentKind,
}

/// The small interface implemented by each supported Basalt fork.
///
/// Adding another fork only requires a new adapter and its release metadata;
/// detection, installation, compatibility checks, and the UI remain shared.
pub trait EngineAdapter: Send + Sync {
    fn variant(&self) -> EngineVariant;
    fn source(&self) -> ReleaseSource;
}

pub struct BlackwellAdapter;
pub struct AdaAdapter;
pub struct AmpereAdapter;

impl EngineAdapter for BlackwellAdapter {
    fn variant(&self) -> EngineVariant {
        EngineVariant::Blackwell
    }

    fn source(&self) -> ReleaseSource {
        ReleaseSource {
            repository: "jesdga95/basalt",
            asset_pattern: AssetPattern::Canonical,
            environment: EnvironmentKind::UvSync,
        }
    }
}

impl EngineAdapter for AdaAdapter {
    fn variant(&self) -> EngineVariant {
        EngineVariant::Ada
    }

    fn source(&self) -> ReleaseSource {
        ReleaseSource {
            repository: "KurrynDev13/Basalt-Ada",
            asset_pattern: AssetPattern::Canonical,
            environment: EnvironmentKind::UvSync,
        }
    }
}

impl EngineAdapter for AmpereAdapter {
    fn variant(&self) -> EngineVariant {
        EngineVariant::Ampere
    }

    fn source(&self) -> ReleaseSource {
        ReleaseSource {
            repository: "dunkman/Basalt-Ampere",
            asset_pattern: AssetPattern::Canonical,
            environment: EnvironmentKind::UvSync,
        }
    }
}

pub fn adapters() -> Vec<Box<dyn EngineAdapter>> {
    vec![
        Box::new(BlackwellAdapter),
        Box::new(AdaAdapter),
        Box::new(AmpereAdapter),
    ]
}

pub fn adapter_for_variant(variant: EngineVariant) -> Option<Box<dyn EngineAdapter>> {
    adapters()
        .into_iter()
        .find(|adapter| adapter.variant() == variant)
}

pub const LEGACY_AMPERE_REPOSITORY: &str = "ildargiv/basalt-3060-12gb";

pub fn adapter_for_repository(repository: &str) -> Option<Box<dyn EngineAdapter>> {
    adapters().into_iter().find(|adapter| {
        let source = adapter.source();
        source.repository == repository
            || (adapter.variant() == EngineVariant::Ampere
                && repository == LEGACY_AMPERE_REPOSITORY)
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuDevice {
    pub index: usize,
    pub name: String,
    pub compute_capability: String,
    pub architecture: EngineVariant,
    pub vram_mb: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineInfo {
    pub version: String,
    pub engine_variant: EngineVariant,
    pub gpu_architecture: EngineVariant,
    pub gpu_name: Option<String>,
    pub gpu_index: Option<usize>,
    pub gpus: Vec<GpuDevice>,
    pub compatible: bool,
    pub warnings: Vec<String>,
}

impl EngineInfo {
    /// Architecture shown beside the application name. The exact version is
    /// deliberately kept separate for the small Settings sidebar label.
    pub fn architecture_label(&self) -> &'static str {
        if self.gpu_architecture != EngineVariant::Unknown {
            self.gpu_architecture.label()
        } else {
            self.engine_variant.label()
        }
    }

    pub fn title_label(&self) -> String {
        let architecture = self.architecture_label();
        if self.version.is_empty() {
            format!("Basalt Studio - {architecture}")
        } else {
            format!("Basalt Studio - {architecture} {}", self.version)
        }
    }
}

fn command_output(program: &Path, args: &[&str]) -> Option<std::process::Output> {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command.output().ok()?;
    output.status.success().then_some(output)
}

fn nvidia_smi_devices() -> Option<Vec<GpuDevice>> {
    // Bare name first (PATH), then the driver's System32 location: a
    // machine whose PATH lacks System32 would otherwise fall through to
    // the Blackwell default and install the wrong engine for a 3080.
    let program = [
        Path::new("nvidia-smi"),
        Path::new(r"C:\Windows\System32\nvidia-smi.exe"),
    ]
    .into_iter()
    .find(|path| command_output(path, &["--version"]).is_some())
    .unwrap_or_else(|| Path::new("nvidia-smi"));
    let output = command_output(
        program,
        &[
            "--query-gpu=index,name,memory.total,compute_cap",
            "--format=csv,noheader,nounits",
        ],
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    for line in stdout.lines() {
        let mut fields = line.splitn(4, ',');
        let (Some(index), Some(name), Some(vram), Some(capability)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Ok(index) = index.trim().parse::<usize>() else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let capability = capability.trim().to_string();
        devices.push(GpuDevice {
            index,
            name: name.to_string(),
            architecture: EngineVariant::from_compute_capability(&capability),
            compute_capability: capability,
            vram_mb: vram.trim().parse::<u64>().ok(),
        });
    }
    (!devices.is_empty()).then_some(devices)
}

fn basalt_device_devices(basalt_dir: &Path) -> Option<Vec<GpuDevice>> {
    let executable = basalt_dir.join("bin").join("basalt-device.exe");
    if !executable.is_file() {
        return None;
    }
    let output = command_output(&executable, &["--list-devices"])?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("device ") {
            if let Some((index, name)) = rest.split_once(": ") {
                if let Ok(index) = index.parse::<usize>() {
                    current = Some((index, name.to_string()));
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("compute capability ") else {
            continue;
        };
        let Some((index, name)) = current.take() else {
            continue;
        };
        let mut fields = rest.split(',');
        let capability = fields.next().unwrap_or_default().trim().to_string();
        let vram_mb = fields.next().and_then(|value| {
            let value = value.trim();
            let number = value.split_whitespace().next()?.parse::<f64>().ok()?;
            Some((number * 1024.0) as u64)
        });
        devices.push(GpuDevice {
            index,
            name,
            architecture: EngineVariant::from_compute_capability(&capability),
            compute_capability: capability,
            vram_mb,
        });
    }
    (!devices.is_empty()).then_some(devices)
}

pub fn detect_gpus(basalt_dir: &Path) -> Vec<GpuDevice> {
    nvidia_smi_devices()
        .or_else(|| basalt_device_devices(basalt_dir))
        .unwrap_or_default()
}

fn detect_version(basalt_dir: &Path) -> Option<String> {
    let executable = basalt_dir.join("bin").join("basalt.exe");
    if !executable.is_file() {
        return None;
    }
    let output = command_output(&executable, &["--version"])?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let version = stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .to_string();
    (!version.is_empty()).then_some(version)
}

fn variant_from_engine_dir(path: &Path) -> Option<EngineVariant> {
    let parent = path.parent()?.file_name()?.to_str()?;
    if !parent.eq_ignore_ascii_case("engines") {
        return None;
    }
    let variant = EngineVariant::from_name(path.file_name()?.to_str()?);
    (variant != EngineVariant::Unknown).then_some(variant)
}

fn variant_from_state(value: &serde_json::Value) -> Option<EngineVariant> {
    if let Some(variant) = value
        .get("basalt_variant")
        .and_then(serde_json::Value::as_str)
        .map(EngineVariant::from_name)
    {
        if variant != EngineVariant::Unknown {
            return Some(variant);
        }
    }
    let repository = value.get("basalt_repo")?.as_str()?;
    adapter_for_repository(repository).map(|adapter| adapter.variant())
}

fn saved_engine_variant() -> Option<EngineVariant> {
    let text = std::fs::read_to_string(crate::presets::state_file()).ok()?;
    let value = serde_json::from_str(&text).ok()?;
    variant_from_state(&value)
}

fn engine_variant_for_install(basalt_dir: &Path, version: &str) -> EngineVariant {
    // Ada and Ampere currently report the base version without a fork suffix.
    // The managed directory and saved release metadata identify them instead.
    variant_from_engine_dir(basalt_dir)
        .or_else(saved_engine_variant)
        .unwrap_or_else(|| EngineVariant::from_tag(version))
}

pub fn detect_engine_info(basalt_dir: &Path, fallback_version: &str) -> EngineInfo {
    let gpus = detect_gpus(basalt_dir);
    let version = detect_version(basalt_dir)
        .or_else(|| (!fallback_version.is_empty()).then(|| fallback_version.to_string()))
        .unwrap_or_default();
    let engine_variant = engine_variant_for_install(basalt_dir, &version);
    let primary = gpus.first();
    let gpu_architecture = primary
        .map(|gpu| gpu.architecture)
        .unwrap_or(EngineVariant::Unknown);
    let mut warnings = Vec::new();
    if gpus.is_empty() {
        warnings.push("No NVIDIA GPU was detected.".to_string());
    }
    if version.is_empty() {
        warnings.push("Basalt is not installed.".to_string());
    }
    let compatible = !version.is_empty()
        && !gpus.is_empty()
        && gpu_architecture != EngineVariant::Unknown
        && (gpu_architecture == engine_variant || engine_variant == EngineVariant::Unknown);
    if !compatible && !version.is_empty() && !gpus.is_empty() {
        warnings.push(format!(
            "The installed {} engine is not compatible with the detected {} main GPU.",
            engine_variant.label(),
            gpu_architecture.label()
        ));
    }
    EngineInfo {
        version,
        engine_variant,
        gpu_architecture,
        gpu_name: primary.map(|gpu| gpu.name.clone()),
        gpu_index: primary.map(|gpu| gpu.index),
        gpus,
        compatible,
        warnings,
    }
}

#[derive(Clone, Debug, Default)]
pub struct FlagMetadata {
    pub models: Option<Vec<String>>,
    pub except: Vec<String>,
    pub doc_type: Option<String>,
    pub binary: Option<String>,
    pub scope: Option<String>,
    pub section: String,
}

#[derive(Clone, Debug, Default)]
pub struct CapabilityManifest {
    /// False for older packages without data/flags.toml. In that case the
    /// station keeps its conservative built-in parameter table.
    pub available: bool,
    pub flags: BTreeMap<String, FlagMetadata>,
    /// Flags declared by the engine's own CLI. Server entries can share a
    /// name with an engine flag, so the merged flag map is not enough to
    /// decide what a direct engine command accepts.
    pub engine_flags: BTreeSet<String>,
}

fn toml_strings(value: Option<&toml::Value>) -> Option<Vec<String>> {
    let values = value?
        .as_array()?
        .iter()
        .filter_map(toml::Value::as_str)
        .map(str::to_string)
        .collect::<Vec<_>>();
    Some(values)
}

fn parse_capability_manifest(text: &str) -> Result<CapabilityManifest, String> {
    let root: toml::Value = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut manifest = CapabilityManifest {
        available: true,
        flags: BTreeMap::new(),
        engine_flags: BTreeSet::new(),
    };
    for section in ["engine", "server"] {
        let Some(entries) = root.get(section).and_then(toml::Value::as_table) else {
            continue;
        };
        for (name, entry) in entries {
            let Some(flag) = entry.get("flag").and_then(toml::Value::as_table) else {
                continue;
            };
            if section == "engine" {
                manifest.engine_flags.insert(name.clone());
            }
            let doc = entry.get("doc").and_then(toml::Value::as_table);
            let metadata = FlagMetadata {
                models: toml_strings(flag.get("models")),
                except: toml_strings(flag.get("except")).unwrap_or_default(),
                doc_type: doc
                    .and_then(|doc| doc.get("type"))
                    .and_then(toml::Value::as_str)
                    .map(str::to_string),
                binary: doc
                    .and_then(|doc| doc.get("binary"))
                    .and_then(toml::Value::as_str)
                    .map(str::to_string),
                scope: flag
                    .get("scope")
                    .and_then(toml::Value::as_str)
                    .map(str::to_string),
                section: section.to_string(),
            };
            // Server entries describe model-entry settings and therefore take
            // precedence over same-named engine entries.
            manifest.flags.insert(name.clone(), metadata);
        }
    }
    Ok(manifest)
}

pub fn capability_manifest_for(basalt_dir: &Path) -> CapabilityManifest {
    let path = basalt_dir.join("data").join("flags.toml");
    let Ok(text) = std::fs::read_to_string(path) else {
        return CapabilityManifest::default();
    };
    parse_capability_manifest(&text).unwrap_or_default()
}

impl CapabilityManifest {
    pub fn is_engine_flag(&self, key: &str) -> bool {
        !self.available || self.engine_flags.contains(key)
    }

    pub fn supports(&self, key: &str, arch: Option<&str>) -> bool {
        if !self.available {
            return true;
        }
        let Some(flag) = self.flags.get(key) else {
            return false;
        };
        if let Some(models) = &flag.models {
            let Some(arch) = arch else {
                return false;
            };
            if !models.iter().any(|candidate| candidate == arch) {
                return false;
            }
        }
        !arch.is_some_and(|arch| flag.except.iter().any(|candidate| candidate == arch))
    }

    /// Whether a flag can appear in a Basalt serve configuration. CLI and
    /// benchmark-only flags stay out of the schema-driven editor.
    pub fn is_serve_config_flag(&self, key: &str) -> bool {
        let Some(flag) = self.flags.get(key) else {
            return false;
        };
        if flag.section == "server" && flag.scope.as_deref() == Some("command-line") {
            return false;
        }
        if flag
            .binary
            .as_deref()
            .is_some_and(|binary| binary.contains("bench"))
        {
            return false;
        }
        if flag
            .binary
            .as_deref()
            .is_some_and(|binary| binary.contains("CLI") && !binary.contains("serve"))
        {
            return false;
        }
        !matches!(
            key,
            "gpu-plan"
                | "list-flags"
                | "plan-reclaim-mib"
                | "ple-delay-us"
                | "eos-ids"
                | "stop-eos"
        )
    }

    /// Return the config section for a flag. Engine flags default to the
    /// engine block; entry flags belong to a model entry.
    pub fn config_scope(&self, key: &str) -> Option<String> {
        let flag = self.flags.get(key)?;
        if flag.scope.as_deref() == Some("command-line") {
            return Some("command-line".into());
        }
        let scope = match flag.scope.as_deref() {
            Some("entry" | "model-entry" | "model") => "model",
            Some("server") => "server",
            Some("engine") => "engine",
            _ if flag.section == "server" => "server",
            _ => "engine",
        };
        Some(scope.into())
    }

    pub fn architecture_supported(&self, arch: Option<&str>) -> bool {
        if !self.available {
            return true;
        }
        let Some(arch) = arch else {
            return true;
        };
        if !crate::models::KNOWN_ARCHITECTURES.contains(&arch) {
            // A new pack may use a new architecture in a newer fork. Do not
            // hide it merely because this station does not know its name.
            return true;
        }
        let supported: BTreeSet<&str> = self
            .flags
            .values()
            .filter_map(|flag| flag.models.as_ref())
            .flatten()
            .map(String::as_str)
            .collect();
        supported.is_empty() || supported.contains(arch)
    }

    /// Read the per-architecture KV list from the engine's own documentation
    /// when available, falling back to the station's conservative table.
    pub fn kv_choices(&self, arch: Option<&str>, fallback: &[&str]) -> Vec<String> {
        if !self.available {
            return fallback.iter().map(|value| value.to_string()).collect();
        }
        let Some(arch) = arch else {
            return fallback.iter().map(|value| value.to_string()).collect();
        };
        let Some(flag) = self.flags.get("kv") else {
            return Vec::new();
        };
        let Some(documentation) = flag.doc_type.as_deref() else {
            return fallback.iter().map(|value| value.to_string()).collect();
        };
        let marker = match arch {
            "qwen4exp" => "Flash-Next and Qwen4-35B-A3B:",
            "deepseek41" => "DeepSeek:",
            "qwen35" => "Qwen3.8-27B:",
            "qwen35moe" => "Qwen3.6-35B-A3B:",
            "hy4flash" => "Hy4-flash:",
            "inkling2" => "Inkling 2 Mini:",
            "ernie55" => "ERNIE-5.5-Flash:",
            "gemma4" => "Gemma 4:",
            "mistral5" => "Mistral 5 Nano:",
            "museglimmer" => "Muse Glimmer 1.5:",
            _ => return fallback.iter().map(|value| value.to_string()).collect(),
        };
        let Some(start) = documentation.find(marker) else {
            return fallback.iter().map(|value| value.to_string()).collect();
        };
        let segment = &documentation[start..];
        let end = segment.find(';').unwrap_or(segment.len());
        let mut choices = Vec::new();
        let mut rest = &segment[..end];
        while let Some(open) = rest.find('`') {
            rest = &rest[open + 1..];
            let Some(close) = rest.find('`') else {
                break;
            };
            let value = &rest[..close];
            if matches!(
                value,
                "fp16" | "int8" | "nvfp4" | "k8v4" | "k8v5" | "fp8" | "f32"
            ) {
                choices.push(value.to_string());
            }
            rest = &rest[close + 1..];
        }
        if choices.is_empty() {
            fallback.iter().map(|value| value.to_string()).collect()
        } else {
            choices
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_follow_gpu_and_fork_names() {
        assert_eq!(
            EngineVariant::from_compute_capability("12.0"),
            EngineVariant::Blackwell
        );
        assert_eq!(
            EngineVariant::from_compute_capability("sm_89"),
            EngineVariant::Ada
        );
        assert_eq!(
            EngineVariant::from_compute_capability("8.6"),
            EngineVariant::Ampere
        );
        assert_eq!(
            EngineVariant::from_compute_capability("8.0"),
            EngineVariant::Ampere
        );
        assert_eq!(EngineVariant::from_tag("v0.10.0-ada.2"), EngineVariant::Ada);
        assert_eq!(
            EngineVariant::from_tag("v0.6.2-sm86-win64-r2"),
            EngineVariant::Ampere
        );
    }

    #[test]
    fn adapters_expose_their_release_sources() {
        let sources: Vec<_> = adapters().iter().map(|adapter| adapter.source()).collect();
        assert!(sources
            .iter()
            .any(|source| source.repository == "jesdga95/basalt"));
        assert!(sources
            .iter()
            .any(|source| source.repository == "KurrynDev13/Basalt-Ada"));
        assert!(sources
            .iter()
            .any(|source| source.repository == "dunkman/Basalt-Ampere"));
        let legacy = adapter_for_repository(LEGACY_AMPERE_REPOSITORY).expect("legacy Ampere");
        assert_eq!(legacy.variant(), EngineVariant::Ampere);
        assert_eq!(legacy.source().repository, "dunkman/Basalt-Ampere");
    }

    #[test]
    fn every_adapter_uses_its_own_windows_release_and_environment() {
        for (variant, repository) in [
            (EngineVariant::Blackwell, "jesdga95/basalt"),
            (EngineVariant::Ada, "KurrynDev13/Basalt-Ada"),
            (EngineVariant::Ampere, "dunkman/Basalt-Ampere"),
        ] {
            let adapter = adapter_for_variant(variant).expect("supported engine adapter");
            let source = adapter.source();
            assert_eq!(source.repository, repository);
            assert_eq!(source.environment, EnvironmentKind::UvSync);
            assert!(matches!(source.asset_pattern, AssetPattern::Canonical));
        }
    }

    #[test]
    fn managed_directories_identify_all_engine_families() {
        for (directory, expected) in [
            ("engines/blackwell", EngineVariant::Blackwell),
            ("engines/ada", EngineVariant::Ada),
            ("engines/ampere", EngineVariant::Ampere),
        ] {
            assert_eq!(
                engine_variant_for_install(Path::new(directory), "v0.10.0"),
                expected
            );
        }
    }

    #[test]
    fn saved_release_metadata_identifies_unsuffixed_forks() {
        for (value, expected) in [
            (
                serde_json::json!({"basalt_variant": "ada"}),
                EngineVariant::Ada,
            ),
            (
                serde_json::json!({"basalt_variant": "ampere"}),
                EngineVariant::Ampere,
            ),
            (
                serde_json::json!({"basalt_repo": "KurrynDev13/Basalt-Ada"}),
                EngineVariant::Ada,
            ),
            (
                serde_json::json!({"basalt_repo": "dunkman/Basalt-Ampere"}),
                EngineVariant::Ampere,
            ),
            (
                serde_json::json!({"basalt_repo": LEGACY_AMPERE_REPOSITORY}),
                EngineVariant::Ampere,
            ),
        ] {
            assert_eq!(variant_from_state(&value), Some(expected));
        }
    }

    #[test]
    fn manifest_filters_flags_and_architectures() {
        let manifest = parse_capability_manifest(
            r#"
            [engine.kv]
            flag = { models = ["qwen4exp", "mistral5"] }
            doc = { type = "Flash-Next and Qwen4-35B-A3B: `fp16`, `nvfp4`; Mistral: `fp8`" }
            [server.max-running]
            flag = { except = ["glm5next"], scope = "entry" }
            "#,
        )
        .unwrap();
        assert!(manifest.supports("kv", Some("qwen4exp")));
        assert!(manifest.is_engine_flag("kv"));
        assert!(!manifest.is_engine_flag("max-running"));
        assert!(!manifest.supports("kv", Some("deepseek41")));
        assert!(!manifest.supports("max-running", Some("glm5next")));
        assert!(!manifest.architecture_supported(Some("deepseek41")));
        assert!(manifest.architecture_supported(Some("futurearch")));
        assert_eq!(
            manifest.kv_choices(Some("qwen4exp"), &["fp16"]),
            vec!["fp16", "nvfp4"]
        );
        assert_eq!(
            manifest.config_scope("max-running").as_deref(),
            Some("model")
        );
    }

    #[test]
    fn config_scopes_follow_the_declared_destination() {
        let manifest = parse_capability_manifest(
            r#"
            [server.model-setting]
            flag = { scope = "entry" }
            [server.server-setting]
            flag = { scope = "server" }
            [server.default-server-setting]
            flag = {}
            [engine.command-line-setting]
            flag = { scope = "command-line" }
            "#,
        )
        .unwrap();
        assert_eq!(
            manifest.config_scope("model-setting").as_deref(),
            Some("model")
        );
        assert_eq!(
            manifest.config_scope("server-setting").as_deref(),
            Some("server")
        );
        assert_eq!(
            manifest.config_scope("default-server-setting").as_deref(),
            Some("server")
        );
        assert_eq!(
            manifest.config_scope("command-line-setting").as_deref(),
            Some("command-line")
        );
    }
}
