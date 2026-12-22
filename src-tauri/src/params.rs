//! Serve-relevant configuration parameters, from `basalt/data/flags.toml`.
//!
//! Every flag with a `doc` row that belongs in a serve config (engine flags
//! and server flags with scope `entry`/`model-entry`), minus the ones that
//! are CLI-only (`tokens`, `max-new`, `gpu-plan`, …), diagnostics
//! (`diag-*`, `dump-*`, `trace-*`, `stats`, …), or fault injection
//! (`ple-delay-us`, `spec-corrupt`, …). Values live in `Preset::extra` as
//! JSON; `build_config` writes only the ones the selected pack takes.
//!
//! `models`/`except` mirror flags.toml. `default` is a JSON literal; a
//! value equal to the default is left out of the config, so the engine's
//! own default applies.

use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Bool,
    Int,
    Float,
    Text,
    Choice(&'static [&'static str]),
    /// `--kv`: choices come from `models::caps`.
    Kv,
    /// `--reasoning-effort`: choices come from `models::efforts` (+ "auto").
    Effort,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// Server flags with scope `entry`: written into `models[0]`.
    Model,
    /// Engine flags: written into the top-level `engine` block.
    Engine,
}

#[allow(dead_code)] // label/group/kind describe the table; build_config uses key/scope/default/applies
pub struct ParamDef {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: Kind,
    pub scope: Scope,
    /// JSON literal of the default; `""` for choices means "unset".
    pub default: &'static str,
    /// `models` from flags.toml; `None` = every architecture.
    pub models: Option<&'static [&'static str]>,
    pub except: &'static [&'static str],
    /// Always write when applicable, even at the default (vision, kv).
    pub always: bool,
}

/// One parameter flattened for the frontend. Schema-backed parameters use
/// owned strings so they can come from the installed engine at runtime.
#[derive(Clone, Debug, Serialize)]
pub struct ParamDto {
    pub key: String,
    pub label: String,
    pub group: String,
    pub kind: String,
    pub choices: Vec<String>,
    pub scope: String,
    pub default: Value,
    pub always: bool,
    pub dynamic: bool,
}

impl ParamDef {
    pub fn default_value(&self) -> Value {
        serde_json::from_str(self.default).unwrap_or(Value::Null)
    }

    /// Value the key-picker inserted for this param (kept for future UI).
    #[allow(dead_code)]
    pub fn sample(&self) -> Value {
        match self.kind {
            Kind::Bool => Value::Bool(true),
            Kind::Int => Value::from(0),
            Kind::Float => Value::from(0.0),
            Kind::Text => Value::String(String::new()),
            Kind::Choice(choices) => choices
                .first()
                .map(|c| Value::String((*c).to_string()))
                .unwrap_or(Value::Null),
            Kind::Kv => Value::String("fp16".into()),
            Kind::Effort => Value::String("auto".into()),
        }
    }

    pub fn applies(&self, arch: Option<&str>, protocol: Option<&str>, vision: bool) -> bool {
        match self.key {
            "vision" => return vision,
            "reasoning-effort" => return crate::models::efforts(arch, protocol).is_some(),
            "kv" => return !crate::models::caps(arch).kv.is_empty(),
            _ => {}
        }
        if let Some(models) = self.models {
            if !arch.is_some_and(|a| models.contains(&a)) {
                return false;
            }
        }
        !self.except.contains(&arch.unwrap_or(""))
    }
}

const ALL: &[&str] = &[];

const fn p(
    key: &'static str,
    label: &'static str,
    group: &'static str,
    kind: Kind,
    scope: Scope,
    default: &'static str,
) -> ParamDef {
    ParamDef {
        key,
        label,
        group,
        kind,
        scope,
        default,
        models: None,
        except: ALL,
        always: false,
    }
}

const fn only(mut d: ParamDef, models: &'static [&'static str]) -> ParamDef {
    d.models = Some(models);
    d
}

const fn always(mut d: ParamDef) -> ParamDef {
    d.always = true;
    d
}

const QWEN4: &[&str] = &["qwen4exp"];
const QWEN4_QWEN35: &[&str] = &["qwen4exp", "qwen35", "qwen35moe"];
const ROUTE_ARCHS: &[&str] = &["qwen4exp", "deepseek41", "hy4flash", "ernie55"];

pub static PARAMS: &[ParamDef] = &[
    // ---- core (the options that used to be hand-built) --------------------
    always(p(
        "kv",
        "KV cache",
        "Core",
        Kind::Kv,
        Scope::Engine,
        "\"fp16\"",
    )),
    only(
        p(
            "ple-io",
            "N-gram table in RAM",
            "Core",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        &["qwen4exp", "deepseek41", "hy4flash"],
    ),
    always(p(
        "vision",
        "Vision",
        "Core",
        Kind::Bool,
        Scope::Model,
        "true",
    )),
    only(
        p(
            "resident-experts",
            "Resident experts",
            "Core",
            Kind::Bool,
            Scope::Engine,
            "true",
        ),
        QWEN4,
    ),
    p(
        "reasoning-effort",
        "Reasoning effort",
        "Core",
        Kind::Effort,
        Scope::Model,
        "\"auto\"",
    ),
    p(
        "temperature",
        "Temperature",
        "Core",
        Kind::Float,
        Scope::Model,
        "1.0",
    ),
    p("top-p", "Top P", "Core", Kind::Float, Scope::Model, "0.95"),
    p("top-k", "Top K", "Core", Kind::Int, Scope::Model, "20"),
    p("min-p", "Min P", "Core", Kind::Float, Scope::Model, "0.0"),
    // ---- sampling ---------------------------------------------------------
    p(
        "presence-penalty",
        "Presence penalty",
        "Sampling",
        Kind::Float,
        Scope::Model,
        "0.0",
    ),
    p(
        "frequency-penalty",
        "Frequency penalty",
        "Sampling",
        Kind::Float,
        Scope::Model,
        "0.0",
    ),
    p(
        "repetition-penalty",
        "Repetition penalty",
        "Sampling",
        Kind::Float,
        Scope::Model,
        "1.0",
    ),
    p(
        "penalty-last-n",
        "Penalty last N",
        "Sampling",
        Kind::Int,
        Scope::Model,
        "0",
    ),
    p("seed", "Seed", "Sampling", Kind::Int, Scope::Model, "0"),
    // ---- thinking ---------------------------------------------------------
    p(
        "reasoning-budget-tokens",
        "Reasoning budget (tokens)",
        "Thinking",
        Kind::Int,
        Scope::Model,
        "0",
    ),
    p(
        "reasoning-wrap-up",
        "Reasoning wrap-up",
        "Thinking",
        Kind::Choice(&["model", "bare"]),
        Scope::Model,
        "\"model\"",
    ),
    p(
        "thinking-loop-tokens",
        "Thinking loop tokens",
        "Thinking",
        Kind::Int,
        Scope::Model,
        "256",
    ),
    p(
        "thinking-max-codeblocks",
        "Thinking max code blocks",
        "Thinking",
        Kind::Int,
        Scope::Model,
        "0",
    ),
    p(
        "video-max-tokens",
        "Video max tokens",
        "Thinking",
        Kind::Int,
        Scope::Model,
        "0",
    ),
    p(
        "answer-room",
        "Answer room",
        "Thinking",
        Kind::Text,
        Scope::Model,
        "\"auto\"",
    ),
    // ---- memory & cache ---------------------------------------------------
    p(
        "prompt-cache-root",
        "Prompt cache root (tokens)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "2048",
    ),
    p(
        "prompt-cache",
        "Prompt cache (checkpoints)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "6",
    ),
    p(
        "checkpoint-pool-mib",
        "Checkpoint pool (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "4096",
    ),
    p(
        "conversation-cache-mib",
        "Conversation cache (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "0",
    ),
    p(
        "conversation-cache-prefault-mib",
        "Conversation cache prefetch (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "0",
    ),
    p(
        "conversation-cache-slots",
        "Conversation cache slots",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "4",
    ),
    p(
        "conversation-cache-min-free-mib",
        "Conversation cache min free (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "2560",
    ),
    p(
        "conversation-cache-min-tokens",
        "Conversation cache min tokens",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "0",
    ),
    p(
        "conversation-idle-seconds",
        "Conversation idle (seconds)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "0",
    ),
    p(
        "conversation-cache-disk-min-tokens",
        "Disk cache min tokens",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "-1",
    ),
    p(
        "conversation-cache-disk-mib",
        "Disk cache (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "0",
    ),
    p(
        "conversation-cache-disk-queue-mib",
        "Disk cache queue (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "4096",
    ),
    p(
        "conversation-cache-eviction",
        "Cache eviction",
        "Memory & cache",
        Kind::Choice(&["lru", "value"]),
        Scope::Engine,
        "\"lru\"",
    ),
    p(
        "conversation-cache-dir",
        "Disk cache dir",
        "Memory & cache",
        Kind::Text,
        Scope::Engine,
        "\"\"",
    ),
    p(
        "ram-reserve-mib",
        "RAM reserve (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "2048",
    ),
    p(
        "stall-seconds",
        "Stall timeout (seconds)",
        "Memory & cache",
        Kind::Int,
        Scope::Engine,
        "60",
    ),
    p(
        "min-free-vram-mib",
        "Min free VRAM (MiB)",
        "Memory & cache",
        Kind::Int,
        Scope::Model,
        "0",
    ),
    p(
        "kv-pool",
        "KV pool",
        "Memory & cache",
        Kind::Text,
        Scope::Model,
        "\"on\"",
    ),
    only(
        p(
            "kv-resident",
            "KV resident (cells)",
            "Memory & cache",
            Kind::Int,
            Scope::Engine,
            "0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "ple-row-cache",
            "PLE row cache (rows)",
            "Memory & cache",
            Kind::Int,
            Scope::Engine,
            "1048576",
        ),
        QWEN4,
    ),
    only(
        p(
            "ple-inflight",
            "PLE inflight reads",
            "Memory & cache",
            Kind::Int,
            Scope::Engine,
            "256",
        ),
        QWEN4,
    ),
    only(
        p(
            "prompt-cache-every",
            "Prompt cache every (tokens)",
            "Memory & cache",
            Kind::Int,
            Scope::Engine,
            "16384",
        ),
        QWEN4,
    ),
    only(
        p(
            "short-read",
            "Short read (tokens)",
            "Memory & cache",
            Kind::Int,
            Scope::Engine,
            "64",
        ),
        QWEN4,
    ),
    // ---- drafting ---------------------------------------------------------
    p(
        "spec",
        "Speculative window",
        "Drafting",
        Kind::Int,
        Scope::Engine,
        "0",
    ),
    p(
        "suffix-draft",
        "Suffix draft (tokens)",
        "Drafting",
        Kind::Int,
        Scope::Engine,
        "3",
    ),
    only(
        p(
            "drafter",
            "Drafter",
            "Drafting",
            Kind::Choice(&["mtp", "dflash2", "dmtp"]),
            Scope::Engine,
            "\"\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "dmtp-weights",
            "DMTp weights",
            "Drafting",
            Kind::Choice(&["bf16", "nvfp4"]),
            Scope::Engine,
            "\"nvfp4\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "draft-experts",
            "Draft experts",
            "Drafting",
            Kind::Int,
            Scope::Engine,
            "32",
        ),
        &["deepseek41", "ernie55"],
    ),
    only(
        p(
            "draft-vocab",
            "Draft vocab file",
            "Drafting",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        &["inkling2", "mistral5", "qwen4exp"],
    ),
    p(
        "draft-log",
        "Draft log file",
        "Drafting",
        Kind::Text,
        Scope::Engine,
        "\"\"",
    ),
    only(
        p(
            "mtp-window",
            "MTP window (cells)",
            "Drafting",
            Kind::Int,
            Scope::Engine,
            "32768",
        ),
        QWEN4,
    ),
    only(
        p(
            "mtp-max-t",
            "MTP max T",
            "Drafting",
            Kind::Int,
            Scope::Engine,
            "0",
        ),
        QWEN4,
    ),
    only(
        p(
            "relaxed-drafting",
            "Relaxed drafting (P)",
            "Drafting",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "route-tail-skip",
            "Route tail skip (R)",
            "Drafting",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        ROUTE_ARCHS,
    ),
    only(
        p(
            "route-prior",
            "Route prior (lambda)",
            "Drafting",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        ROUTE_ARCHS,
    ),
    only(
        p(
            "no-prompt-skip",
            "No prompt skip",
            "Drafting",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        &["deepseek41"],
    ),
    p(
        "script-filter",
        "Script filter",
        "Drafting",
        Kind::Choice(&["auto", "ban-cjk", "ban-latin", "off"]),
        Scope::Engine,
        "\"off\"",
    ),
    // ---- GPU --------------------------------------------------------------
    p("gpu", "GPU", "GPU", Kind::Text, Scope::Model, "\"0\""),
    p(
        "gpu-mode",
        "GPU mode",
        "GPU",
        Kind::Choice(&["peer", "split", "tensor"]),
        Scope::Model,
        "\"\"",
    ),
    p(
        "gpu-share",
        "GPU share",
        "GPU",
        Kind::Text,
        Scope::Model,
        "\"\"",
    ),
    p(
        "expert-cache",
        "Expert cache",
        "GPU",
        Kind::Text,
        Scope::Engine,
        "\"auto\"",
    ),
    p(
        "peer-reserve-mib",
        "Peer reserve (MiB)",
        "GPU",
        Kind::Int,
        Scope::Engine,
        "600",
    ),
    only(
        p(
            "peer-exclusive",
            "Peer exclusive",
            "GPU",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        QWEN4,
    ),
    only(
        p(
            "mmap-experts",
            "Mmap experts",
            "GPU",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        QWEN4,
    ),
    only(
        p(
            "resident-cpu-experts",
            "Resident CPU experts",
            "GPU",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        QWEN4,
    ),
    only(
        p(
            "resident-budget-gib",
            "Resident budget (GiB)",
            "GPU",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "shared-expert-arena",
            "Shared expert arena",
            "GPU",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "vram-elastic",
            "VRAM elastic",
            "GPU",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        QWEN4,
    ),
    only(
        p(
            "vram-segment-mib",
            "VRAM segment (MiB)",
            "GPU",
            Kind::Int,
            Scope::Engine,
            "512",
        ),
        QWEN4,
    ),
    only(
        p(
            "no-pool",
            "No pool",
            "GPU",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        QWEN4,
    ),
    only(
        p(
            "no-prompt-split",
            "No prompt split",
            "GPU",
            Kind::Bool,
            Scope::Engine,
            "false",
        ),
        QWEN4,
    ),
    only(
        p(
            "adapt-every",
            "Adapt every",
            "GPU",
            Kind::Int,
            Scope::Engine,
            "4",
        ),
        QWEN4,
    ),
    only(
        p(
            "adapt-decay",
            "Adapt decay",
            "GPU",
            Kind::Float,
            Scope::Engine,
            "0.7",
        ),
        QWEN4,
    ),
    only(
        p(
            "prefill-cpu-share",
            "Prefill CPU share",
            "GPU",
            Kind::Float,
            Scope::Engine,
            "0.6",
        ),
        QWEN4,
    ),
    only(
        p(
            "adapt-swaps",
            "Adapt swaps",
            "GPU",
            Kind::Int,
            Scope::Engine,
            "96",
        ),
        QWEN4,
    ),
    only(
        p(
            "peer-adapt-swaps",
            "Peer adapt swaps",
            "GPU",
            Kind::Int,
            Scope::Engine,
            "-1",
        ),
        QWEN4,
    ),
    only(
        p(
            "prefill",
            "Prefill",
            "GPU",
            Kind::Text,
            Scope::Engine,
            "\"auto\"",
        ),
        QWEN4,
    ),
    // ---- RoPE / context ---------------------------------------------------
    only(
        p(
            "rope-scaling",
            "RoPE scaling",
            "RoPE / context",
            Kind::Choice(&["none", "linear", "yarn"]),
            Scope::Engine,
            "\"\"",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "rope-scale",
            "RoPE scale",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "0.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "rope-freq-base",
            "RoPE freq base",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "0.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "rope-freq-scale",
            "RoPE freq scale",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "0.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "yarn-orig-ctx",
            "YaRN orig context",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "0.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "yarn-ext-factor",
            "YaRN ext factor",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "-1.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "yarn-attn-factor",
            "YaRN attn factor",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "1.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "yarn-beta-fast",
            "YaRN beta fast",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "32.0",
        ),
        QWEN4_QWEN35,
    ),
    only(
        p(
            "yarn-beta-slow",
            "YaRN beta slow",
            "RoPE / context",
            Kind::Float,
            Scope::Engine,
            "1.0",
        ),
        QWEN4_QWEN35,
    ),
    // ---- engine -----------------------------------------------------------
    p(
        "idle-unload",
        "Idle unload (seconds)",
        "Engine",
        Kind::Float,
        Scope::Model,
        "0.0",
    ),
    p(
        "idle-sleep",
        "Idle sleep (seconds)",
        "Engine",
        Kind::Float,
        Scope::Model,
        "0.0",
    ),
    p(
        "media-cache",
        "Media cache",
        "Engine",
        Kind::Bool,
        Scope::Model,
        "false",
    ),
    p(
        "fit-max-tokens",
        "Fit max tokens",
        "Engine",
        Kind::Bool,
        Scope::Model,
        "false",
    ),
    p(
        "grammar",
        "Grammar",
        "Engine",
        Kind::Bool,
        Scope::Model,
        "true",
    ),
    p(
        "vision-exe",
        "Vision executable",
        "Engine",
        Kind::Text,
        Scope::Model,
        "\"\"",
    ),
    p(
        "expert-profile",
        "Expert profile",
        "Engine",
        Kind::Text,
        Scope::Engine,
        "\"\"",
    ),
    p(
        "turn-token",
        "Turn token",
        "Engine",
        Kind::Int,
        Scope::Engine,
        "-1",
    ),
    p(
        "tail-role-token",
        "Tail role token",
        "Engine",
        Kind::Int,
        Scope::Engine,
        "-1",
    ),
    only(
        p(
            "control-vector",
            "Control vector file",
            "Engine",
            Kind::Text,
            Scope::Engine,
            "\"\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "cvec-mode",
            "Control vector mode",
            "Engine",
            Kind::Choice(&["project", "add"]),
            Scope::Engine,
            "\"add\"",
        ),
        QWEN4,
    ),
    only(
        p(
            "cvec-dir",
            "Control vector dir",
            "Engine",
            Kind::Text,
            Scope::Engine,
            "\"per-layer\"",
        ),
        QWEN4,
    ),
];

pub fn by_key(key: &str) -> Option<&'static ParamDef> {
    PARAMS.iter().find(|d| d.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        let mut keys = std::collections::HashSet::new();
        for d in PARAMS {
            assert!(keys.insert(d.key), "duplicate param {}", d.key);
            assert!(!d.label.is_empty());
            assert!(
                serde_json::from_str::<Value>(d.default).is_ok(),
                "bad default for {}",
                d.key
            );
            if let Kind::Choice(choices) = d.kind {
                assert!(!choices.is_empty());
            }
        }
        // arch gating spot checks
        assert!(by_key("ple-io")
            .unwrap()
            .applies(Some("qwen4exp"), None, false));
        assert!(!by_key("ple-io")
            .unwrap()
            .applies(Some("mistral5"), None, false));
        assert!(by_key("resident-experts")
            .unwrap()
            .applies(Some("qwen4exp"), None, false));
        assert!(!by_key("resident-experts")
            .unwrap()
            .applies(Some("museglimmer"), None, false));
        assert!(by_key("kv")
            .unwrap()
            .applies(Some("museglimmer"), None, false));
        assert!(!by_key("kv").unwrap().applies(Some("glm5next"), None, false));
        assert!(by_key("vision")
            .unwrap()
            .applies(Some("mistral5"), None, true));
        assert!(!by_key("vision")
            .unwrap()
            .applies(Some("mistral5"), None, false));
        assert!(by_key("reasoning-effort").unwrap().applies(
            Some("qwen4exp"),
            Some("qwen4"),
            false
        ));
        assert!(!by_key("reasoning-effort")
            .unwrap()
            .applies(Some("gemma4"), None, false));
    }
}
