use crate::engine::CapabilityManifest;
use crate::params::{ParamDto, PARAMS};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// Read serve settings from the schema shipped with the active engine. The
/// existing typed parameter table remains the fallback for older packages.
pub fn params_for(
    basalt_dir: &Path,
    arch: Option<&str>,
    vision: bool,
    manifest: &CapabilityManifest,
) -> Vec<ParamDto> {
    if !manifest.available {
        return Vec::new();
    }
    let path = basalt_dir
        .join("docs")
        .join("configuration")
        .join("basalt_config.schema.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let mut seen: BTreeSet<String> = PARAMS.iter().map(|param| param.key.to_string()).collect();
    let mut output = Vec::new();
    for (pointer, fallback_scope) in [
        ("/$defs/modelSettings/properties", "model"),
        ("/$defs/engineFlags/properties", "engine"),
        ("/properties/server/properties", "server"),
    ] {
        let Some(properties) = root.pointer(pointer).and_then(Value::as_object) else {
            continue;
        };
        for (key, spec) in properties {
            if seen.contains(key)
                || is_managed_key(key)
                || !manifest.supports(key, arch)
                || !manifest.is_serve_config_flag(key)
            {
                continue;
            }
            if !vision
                && matches!(
                    key.as_str(),
                    "media-cache" | "vision-exe" | "video-max-tokens"
                )
            {
                continue;
            }
            let scope = manifest
                .config_scope(key)
                .unwrap_or_else(|| fallback_scope.to_string());
            if !matches!(
                scope.as_str(),
                "model" | "entry" | "model-entry" | "engine" | "server"
            ) {
                continue;
            }
            if let Some(param) = from_schema(key, spec, &scope) {
                seen.insert(key.clone());
                output.push(param);
            }
        }
    }
    output
}

fn is_managed_key(key: &str) -> bool {
    matches!(
        key,
        "host" | "port" | "allowed-host" | "max-context" | "max-running"
    )
}

fn from_schema(key: &str, spec: &Value, scope: &str) -> Option<ParamDto> {
    let (kind, choices) = schema_kind(spec);
    let scope = match scope {
        "entry" | "model-entry" | "model" => "model",
        "server" => "server",
        _ => "engine",
    };
    let default = spec.get("default").cloned().unwrap_or_else(|| match kind {
        "bool" => Value::Bool(false),
        "int" | "float" => Value::from(0),
        _ => Value::String(String::new()),
    });
    Some(ParamDto {
        key: key.to_string(),
        label: label_for(key),
        group: group_for(key).to_string(),
        kind: kind.to_string(),
        choices,
        scope: scope.to_string(),
        default,
        always: false,
        dynamic: true,
    })
}

fn schema_kind(spec: &Value) -> (&'static str, Vec<String>) {
    if let Some(values) = spec.get("enum").and_then(Value::as_array) {
        if values.iter().all(Value::is_string) {
            return (
                "choice",
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            );
        }
        if values.len() == 1 && values[0].is_boolean() {
            return ("bool", Vec::new());
        }
    }
    let constants = string_constants(spec);
    if !constants.is_empty() {
        return ("choice", constants);
    }
    let types = schema_types(spec);
    if types.len() == 1 {
        return match types[0].as_str() {
            "boolean" => ("bool", Vec::new()),
            "integer" => ("int", Vec::new()),
            "number" => ("float", Vec::new()),
            _ => ("text", Vec::new()),
        };
    }
    ("text", Vec::new())
}

fn string_constants(spec: &Value) -> Vec<String> {
    let mut output = Vec::new();
    collect_string_constants(spec, &mut output);
    output
}

fn collect_string_constants(spec: &Value, output: &mut Vec<String>) {
    if let Some(value) = spec.get("const").and_then(Value::as_str) {
        output.push(value.to_string());
    }
    for keyword in ["anyOf", "oneOf", "allOf"] {
        if let Some(values) = spec.get(keyword).and_then(Value::as_array) {
            for value in values {
                collect_string_constants(value, output);
            }
        }
    }
}

fn schema_types(spec: &Value) -> Vec<String> {
    let mut types = BTreeSet::new();
    collect_types(spec, &mut types);
    types.into_iter().collect()
}

fn collect_types(spec: &Value, output: &mut BTreeSet<String>) {
    if let Some(kind) = spec.get("type") {
        if let Some(kind) = kind.as_str() {
            output.insert(kind.to_string());
        } else if let Some(kinds) = kind.as_array() {
            for kind in kinds.iter().filter_map(Value::as_str) {
                output.insert(kind.to_string());
            }
        }
    }
    if let Some(value) = spec.get("const") {
        let kind = match value {
            Value::Bool(_) => "boolean",
            Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            _ => "null",
        };
        output.insert(kind.to_string());
    }
    for keyword in ["anyOf", "oneOf", "allOf"] {
        if let Some(values) = spec.get(keyword).and_then(Value::as_array) {
            for value in values {
                collect_types(value, output);
            }
        }
    }
}

fn label_for(key: &str) -> String {
    let mut label = key.replace(['-', '_'], " ");
    if let Some(first) = label.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    for (prefix, replacement) in [
        ("Gpu", "GPU"),
        ("Kv", "KV"),
        ("Vram", "VRAM"),
        ("Ram", "RAM"),
        ("Api", "API"),
    ] {
        if label.starts_with(prefix) {
            label.replace_range(..prefix.len(), replacement);
            break;
        }
    }
    label
}

fn group_for(key: &str) -> &'static str {
    if key.starts_with("conversation")
        || key.starts_with("prompt-cache")
        || key.starts_with("checkpoint")
        || matches!(key, "turn-token" | "tail-role-token" | "ram-reserve-mib")
    {
        "Conversation cache"
    } else if key.starts_with("gpu")
        || key.starts_with("peer")
        || key.starts_with("adapt")
        || key.starts_with("resident")
        || key.starts_with("mmap")
        || key.starts_with("shared-expert")
        || key.starts_with("vram")
        || key.starts_with("expert")
        || key.starts_with("ple-")
        || key.starts_with("pool-")
        || key.starts_with("prefill")
        || key == "no-pool"
        || key == "no-prompt-split"
    {
        "GPU"
    } else if key.starts_with("vision")
        || key.starts_with("media")
        || key.starts_with("image")
        || key.starts_with("video")
    {
        "Vision"
    } else if key.starts_with("control") || key.starts_with("cvec") {
        "Control vectors"
    } else if key.starts_with("spec")
        || key.starts_with("draft")
        || key.starts_with("drafter")
        || key.starts_with("mtp")
        || key.starts_with("dspark")
        || key.starts_with("dfly")
        || key.starts_with("suffix")
    {
        "Drafting"
    } else if key.starts_with("temperature")
        || key.starts_with("top-")
        || key.starts_with("min-")
        || key.starts_with("penalty")
        || key.starts_with("presence")
        || key.starts_with("frequency")
        || key.starts_with("thinking")
        || key.starts_with("reasoning")
        || key.starts_with("xtc")
        || key.starts_with("dynatemp")
        || key.starts_with("smoothing")
        || matches!(key, "seed" | "answer-room" | "relaxed-drafting")
    {
        "Sampling"
    } else {
        "Advanced"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn schema_types_choose_controls() {
        assert_eq!(schema_kind(&json!({"type": "boolean"})).0, "bool");
        assert_eq!(schema_kind(&json!({"type": "integer"})).0, "int");
        assert_eq!(schema_kind(&json!({"type": "number"})).0, "float");
        assert_eq!(schema_kind(&json!({"enum": ["one", "two"]})).0, "choice");
        assert_eq!(
            schema_kind(&json!({"anyOf": [{"const": true}, {"type": "string"}]})).0,
            "text"
        );
    }

    #[test]
    fn labels_and_groups_are_stable() {
        assert_eq!(label_for("gpu-mode"), "GPU mode");
        assert_eq!(group_for("conversation-cache-mib"), "Conversation cache");
        assert_eq!(group_for("new-setting"), "Advanced");
    }

    #[test]
    fn schema_reads_model_and_server_sections() {
        let temp = tempfile::tempdir().unwrap();
        let config_dir = temp.path().join("docs/configuration");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(
            config_dir.join("basalt_config.schema.json"),
            serde_json::json!({
                "$defs": {
                    "modelSettings": {"properties": {
                        "model-setting": {"type": "boolean"},
                        "max-running": {"type": "integer"}
                    }},
                    "engineFlags": {"properties": {}}
                },
                "properties": {"server": {"properties": {
                    "server-setting": {"type": "boolean"},
                    "port": {"type": "integer"}
                }}}
            })
            .to_string(),
        )
        .unwrap();
        let flag = |scope: &str| crate::engine::FlagMetadata {
            scope: Some(scope.to_string()),
            section: "server".to_string(),
            ..Default::default()
        };
        let manifest = crate::engine::CapabilityManifest {
            available: true,
            engine_flags: Default::default(),
            flags: [
                ("model-setting", flag("entry")),
                ("max-running", flag("entry")),
                ("server-setting", flag("server")),
                ("port", flag("server")),
            ]
            .into_iter()
            .map(|(key, metadata)| (key.to_string(), metadata))
            .collect(),
        };
        let params = params_for(temp.path(), None, true, &manifest);
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].key, "model-setting");
        assert_eq!(params[0].scope, "model");
        assert_eq!(params[1].key, "server-setting");
        assert_eq!(params[1].scope, "server");
    }
}
