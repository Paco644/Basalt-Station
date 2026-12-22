use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct PackInfo {
    pub file: String,
    /// architecture id from the pack's `meta` section (`qwen4exp`, `mistral5`, …),
    /// `None` when the file cannot be read
    pub arch: Option<String>,
    /// the pack carries a vision projector (`vision/mmproj` section / `meta.vision`)
    pub vision: bool,
    /// chat protocol from `gguf_kv.tokenizer.chat_protocol` ("qwen4" for the
    /// Qwen4 encoder dialect, else `None`): `qwen4exp` packs take two dialects
    pub chat_protocol: Option<String>,
}

/// Cached scan: reading each pack's meta section costs ~1.7 s for the
/// current library, so `get_capabilities` / `scan_models` must not redo it
/// on every model pick. `force` rescans (sheet open, in case packs were
/// added mid-session); everything else reuses the cache.
static CACHE: std::sync::OnceLock<
    std::sync::RwLock<std::collections::HashMap<PathBuf, Vec<PackInfo>>>,
> = std::sync::OnceLock::new();

pub fn scan_cached(models_dir: &Path, force: bool) -> Vec<PackInfo> {
    let cache = CACHE.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
    if !force {
        if let Ok(cached) = cache.read() {
            if let Some(packs) = cached.get(models_dir) {
                if !packs.is_empty() {
                    return packs.clone();
                }
            }
        }
    }
    let fresh = scan(models_dir);
    if let Ok(mut w) = cache.write() {
        w.insert(models_dir.to_path_buf(), fresh.clone());
    }
    fresh
}

fn scan_into(models_dir: &Path, dir: &Path, out: &mut Vec<PackInfo>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            scan_into(models_dir, &path, out);
            continue;
        }
        if !file_type.is_file()
            || !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("basalt"))
        {
            continue;
        }
        let Ok(relative) = path.strip_prefix(models_dir) else {
            continue;
        };
        let (arch, vision, chat_protocol) = inspect(&path);
        out.push(PackInfo {
            file: relative.to_string_lossy().replace('\\', "/"),
            arch,
            vision,
            chat_protocol,
        });
    }
}

pub fn scan(models_dir: &Path) -> Vec<PackInfo> {
    let mut out = Vec::new();
    scan_into(models_dir, models_dir, &mut out);
    out.sort_by_key(|p| p.file.to_lowercase());
    out
}

// ---------------------------------------------------------------- pack inspection
//
// A .basalt file is a 64 KiB header (magic `BASALTMF`, version 2 or 3) with a
// table of named sections, then the sections themselves, 2 MiB aligned. The
// `meta` section is a JSON document holding the pack's `arch` (or
// `gguf_kv.general.architecture`) and a `vision` entry when it has a vision
// projector. A pack in parts keeps the table in part 1 and each section's
// part number in its entry. This mirrors basalt/tools/model_file.py; only the
// header and `meta` are read, never the weights.

const HEADER_LEN: usize = 64 << 10;
const HEADER_SIZE: usize = 64; // struct <8sIIQBB6s32s
const ENTRY_SIZE: usize = 128; // struct <64sQQ32sB15s: name, offset, size, sha256, part

/// Part `index` (0-based, > 0) of the pack whose part 1 is `first`.
fn part_path(first: &Path, index: usize) -> Option<PathBuf> {
    let name = first.file_name()?.to_str()?;
    let stem = name.strip_suffix("-01.basalt")?;
    Some(first.with_file_name(format!("{stem}-{:02}.basalt", index + 1)))
}

fn read_u32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u64(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

/// `(arch, has_vision, chat_protocol)` from a pack file; `(None, false, None)` when unreadable.
fn inspect(path: &Path) -> (Option<String>, bool, Option<String>) {
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return (None, false, None),
    };
    let mut head = vec![0u8; HEADER_LEN];
    if f.read_exact(&mut head).is_err() || &head[0..8] != b"BASALTMF" {
        return (None, false, None);
    }
    let Some(version) = read_u32(&head[8..12]) else {
        return (None, false, None);
    };
    if !(2..=3).contains(&version) {
        return (None, false, None);
    }
    let Some(n) = read_u32(&head[12..16]).map(|value| value as usize) else {
        return (None, false, None);
    };
    let Some(entries_end) = n
        .checked_mul(ENTRY_SIZE)
        .and_then(|size| HEADER_SIZE.checked_add(size))
    else {
        return (None, false, None);
    };
    if entries_end > HEADER_LEN {
        return (None, false, None);
    }
    let mut meta: Option<(u64, u64, u8)> = None; // offset, size, part
    let mut vision = false;
    for i in 0..n {
        let e = &head[HEADER_SIZE + i * ENTRY_SIZE..HEADER_SIZE + (i + 1) * ENTRY_SIZE];
        let end = e[..64].iter().position(|&b| b == 0).unwrap_or(64);
        let name = std::str::from_utf8(&e[..end]).unwrap_or("");
        if name == "meta" {
            let (Some(offset), Some(size)) = (read_u64(&e[64..72]), read_u64(&e[72..80])) else {
                return (None, vision, None);
            };
            meta = Some((offset, size, e[112]));
        }
        if name == "vision/mmproj" {
            vision = true;
        }
    }
    let Some((off, size, part)) = meta else {
        return (None, vision, None);
    };
    // meta is ~10 MiB; refuse a corrupt header claiming something absurd.
    if size > 256 << 20 {
        return (None, vision, None);
    }
    let src = if part == 0 {
        path.to_path_buf()
    } else {
        match part_path(path, part as usize) {
            Some(p) => p,
            None => return (None, vision, None),
        }
    };
    let mut f = match std::fs::File::open(&src) {
        Ok(f) => f,
        Err(_) => return (None, vision, None),
    };
    if f.seek(SeekFrom::Start(off)).is_err() {
        return (None, vision, None);
    }
    let Ok(size) = usize::try_from(size) else {
        return (None, vision, None);
    };
    let mut buf = vec![0u8; size];
    if f.read_exact(&mut buf).is_err() {
        return (None, vision, None);
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf) else {
        return (None, vision, None);
    };
    let arch = v
        .get("arch")
        .and_then(|a| a.as_str())
        .or_else(|| {
            v.get("gguf_kv")
                .and_then(|g| g.get("general.architecture"))
                .and_then(|a| a.as_str())
        })
        .map(str::to_string);
    let chat_protocol = v
        .get("gguf_kv")
        .and_then(|g| g.get("tokenizer.chat_protocol"))
        .and_then(|a| a.as_str())
        .map(str::to_string);
    if v.get("vision").is_some() {
        vision = true;
    }
    // In-engine dialects store the tower with the text tensors instead of a
    // `vision/mmproj` section (mistral5, museglimmer): the server takes
    // --vision dynamic when gguf_kv carries `{arch}.vision.block_count`.
    if !vision {
        if let Some(kv) = v.get("gguf_kv").and_then(|k| k.as_object()) {
            vision = kv.keys().any(|k| k.ends_with(".vision.block_count"));
        }
    }
    (arch, vision, chat_protocol)
}

// ---------------------------------------------------------------- capabilities
//
// Architecture ids known by this station. New ids are still allowed through
// the engine compatibility layer so a newer fork can support them.
pub const KNOWN_ARCHITECTURES: &[&str] = &[
    "qwen4exp",
    "deepseek41",
    "qwen35",
    "qwen35moe",
    "hy4flash",
    "inkling2",
    "ernie55",
    "gemma4",
    "mistral5",
    "museglimmer",
    "glm5next",
];

// What the engine takes for an architecture, per basalt/data/flags.toml
// (each flag's `models` list; the kv set per model from the `kv` doc text).
// An architecture the station does not know gets only the safe `fp16`.

#[derive(Clone, Copy, Debug)]
pub struct Caps {
    /// accepted `--kv` values, first = the engine's default; empty = no --kv
    pub kv: &'static [&'static str],
    /// `--ple-io` (the n-gram table): only the models with one
    pub ple_io: bool,
    /// `--max-running`: every model but the single-slot ones (ernie55, glm5next)
    pub max_running: bool,
}

impl Caps {
    pub fn default_kv(&self) -> &'static str {
        self.kv.first().copied().unwrap_or("fp16")
    }
}

pub fn caps(arch: Option<&str>) -> Caps {
    let mk = |kv: &'static [&'static str], ple_io: bool, max_running: bool| Caps {
        kv,
        ple_io,
        max_running,
    };
    match arch {
        Some("qwen4exp") => mk(&["fp16", "int8", "nvfp4", "k8v4", "k8v5"], true, true),
        Some("deepseek41") => mk(&["fp8", "fp16"], true, true),
        Some("hy4flash") => mk(&["fp16", "fp8", "f32"], true, true),
        Some("qwen35") | Some("qwen35moe") => mk(&["fp16", "int8", "nvfp4", "k8v5"], false, true),
        Some("inkling2") => mk(&["fp16", "fp8", "int8", "nvfp4"], false, true),
        Some("ernie55") => mk(&["fp8", "fp16"], false, false),
        Some("gemma4") => mk(&["fp16", "fp8"], false, true),
        Some("mistral5") => mk(&["fp8", "int8"], false, true),
        Some("museglimmer") => mk(&["fp16", "fp8", "int8", "nvfp4"], false, true),
        // GLM 5.3: no --kv flag at all, single slot
        Some("glm5next") => mk(&[], false, false),
        _ => mk(&["fp16"], false, true),
    }
}

// ---------------------------------------------------------------- reasoning effort
//
// The effort spellings a pack's dialect actually distinguishes, in ascending
// strength. This is the station-side twin of the server's own detection
// (Service.effort_tiers probes each tier through the template and dedups
// tiers that render the same prompt): tiers that a dialect's `effort_level()`
// maps onto the same template level are one level, so only the spellings
// that reach distinct levels are listed. `None` = the dialect takes no
// reasoning effort at all (caps.supports_reasoning_effort is false). The
// "auto" spelling is not a level: it omits --reasoning-effort so the model's
// template decides, and is always offered by the UI.

/// All spellings the server flag accepts, ascending.
pub const ALL_EFFORTS: &[&str] = &["none", "low", "medium", "high", "xhigh", "max"];
// Qwen Jinja dialect (qwen35/qwen35moe, and qwen4exp without the qwen4
// protocol): high and max both become xhigh.
const QWEN_EFFORTS: &[&str] = &["none", "low", "medium", "xhigh"];
// Qwen4 encoder dialect: medium becomes high, max/xhigh become xhigh.
const QWEN4_EFFORTS: &[&str] = &["none", "low", "high", "xhigh"];
// DeepSeek: identity; only max and xhigh collide (both spellings -> max).
const DEEPSEEK_EFFORTS: &[&str] = &["none", "low", "medium", "high", "max"];
// ERNIE: high, max and xhigh all become high.
const ERNIE_EFFORTS: &[&str] = &["none", "low", "medium", "high"];
// Hy4-flash: everything but max becomes high.
const HY4_EFFORTS: &[&str] = &["none", "high", "max"];
// GLM: only low, high and its own max.
const GLM_EFFORTS: &[&str] = &["none", "low", "high", "max"];
// Mistral 5: medium becomes high, xhigh becomes max, and `none` renders as
// low (no thinking switch), so there is no distinct thinking-off level.
const MISTRAL_EFFORTS: &[&str] = &["low", "high", "max"];
// Muse Glimmer: max becomes xhigh.
const GLIMMER_EFFORTS: &[&str] = &["none", "low", "medium", "high", "xhigh"];
// Inkling 2: every spelling is its own level (numbers are hundredths).
const INKLING_EFFORTS: &[&str] = &["none", "low", "medium", "high", "max"];

pub fn efforts(arch: Option<&str>, chat_protocol: Option<&str>) -> Option<&'static [&'static str]> {
    match arch {
        Some("gemma4") => None,
        Some("qwen4exp") if chat_protocol == Some("qwen4") => Some(QWEN4_EFFORTS),
        Some("qwen4exp") | Some("qwen35") | Some("qwen35moe") => Some(QWEN_EFFORTS),
        Some("deepseek41") => Some(DEEPSEEK_EFFORTS),
        Some("ernie55") => Some(ERNIE_EFFORTS),
        Some("hy4flash") => Some(HY4_EFFORTS),
        Some("glm5next") => Some(GLM_EFFORTS),
        Some("mistral5") => Some(MISTRAL_EFFORTS),
        Some("museglimmer") => Some(GLIMMER_EFFORTS),
        Some("inkling2") => Some(INKLING_EFFORTS),
        _ => Some(ALL_EFFORTS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_follow_flags_toml() {
        let q = caps(Some("qwen4exp"));
        assert!(q.ple_io && q.max_running);
        assert_eq!(q.kv, &["fp16", "int8", "nvfp4", "k8v4", "k8v5"]);
        let m = caps(Some("mistral5"));
        assert!(!m.ple_io && m.max_running);
        assert_eq!(m.kv, &["fp8", "int8"]);
        let g = caps(Some("glm5next"));
        assert!(g.kv.is_empty() && !g.max_running);
        assert_eq!(caps(None).default_kv(), "fp16");
    }

    #[test]
    fn caps_for_every_known_arch() {
        let cases: &[(&str, &[&str])] = &[
            ("qwen4exp", &["fp16", "int8", "nvfp4", "k8v4", "k8v5"]),
            ("deepseek41", &["fp8", "fp16"]),
            ("hy4flash", &["fp16", "fp8", "f32"]),
            ("qwen35", &["fp16", "int8", "nvfp4", "k8v5"]),
            ("qwen35moe", &["fp16", "int8", "nvfp4", "k8v5"]),
            ("inkling2", &["fp16", "fp8", "int8", "nvfp4"]),
            ("ernie55", &["fp8", "fp16"]),
            ("gemma4", &["fp16", "fp8"]),
            ("mistral5", &["fp8", "int8"]),
            ("museglimmer", &["fp16", "fp8", "int8", "nvfp4"]),
            ("glm5next", &[]),
        ];
        for (arch, kv) in cases {
            assert_eq!(caps(Some(arch)).kv, *kv, "{arch}");
            assert_eq!(
                caps(Some(arch)).default_kv(),
                kv.first().copied().unwrap_or("fp16"),
                "{arch}"
            );
        }
        assert!(!caps(Some("ernie55")).max_running);
        assert!(!caps(Some("glm5next")).max_running);
        assert!(caps(Some("deepseek41")).ple_io);
        assert!(!caps(Some("museglimmer")).ple_io);
        // Unknown architecture: safe fp16-only fallback.
        assert_eq!(caps(Some("nope")).kv, &["fp16"]);
        assert_eq!(caps(None).kv, &["fp16"]);
    }

    #[test]
    fn efforts_cover_remaining_dialects() {
        assert_eq!(efforts(Some("deepseek41"), None), Some(DEEPSEEK_EFFORTS));
        assert_eq!(efforts(Some("ernie55"), None), Some(ERNIE_EFFORTS));
        assert_eq!(efforts(Some("hy4flash"), None), Some(HY4_EFFORTS));
        assert_eq!(efforts(Some("glm5next"), None), Some(GLM_EFFORTS));
        assert_eq!(efforts(Some("mistral5"), None), Some(MISTRAL_EFFORTS));
        assert_eq!(efforts(Some("museglimmer"), None), Some(GLIMMER_EFFORTS));
        assert_eq!(efforts(Some("inkling2"), None), Some(INKLING_EFFORTS));
        assert_eq!(efforts(Some("unknown-arch"), None), Some(ALL_EFFORTS));
        assert_eq!(efforts(None, None), Some(ALL_EFFORTS));
    }

    #[test]
    fn efforts_follow_dialect_maps() {
        // qwen4exp distinguishes by protocol: encoder vs Jinja template
        assert_eq!(
            efforts(Some("qwen4exp"), Some("qwen4")),
            Some(QWEN4_EFFORTS)
        );
        assert_eq!(efforts(Some("qwen4exp"), None), Some(QWEN_EFFORTS));
        assert_eq!(efforts(Some("qwen35"), None), Some(QWEN_EFFORTS));
        assert_eq!(efforts(Some("gemma4"), None), None);
        assert_eq!(efforts(Some("mistral5"), None), Some(MISTRAL_EFFORTS));
        assert_eq!(efforts(Some("hy4flash"), None), Some(HY4_EFFORTS));
        assert_eq!(efforts(None, None), Some(ALL_EFFORTS));
        // nearest: max collapses to xhigh on Qwen, medium to high on Mistral
    }

    #[test]
    fn inspect_rejects_an_oversized_section_table() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("bad.basalt");
        let mut header = vec![0u8; HEADER_LEN];
        header[..8].copy_from_slice(b"BASALTMF");
        header[8..12].copy_from_slice(&2u32.to_le_bytes());
        header[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&path, header).unwrap();
        assert_eq!(inspect(&path), (None, false, None));
    }

    #[test]
    fn inspect_real_packs() {
        // Reads only the 64 KiB header and the meta section of each pack.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(|p| p.join("models"))
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("models"));
        if !dir.is_dir() {
            return;
        }
        let by_file: std::collections::HashMap<String, (Option<String>, bool, Option<String>)> =
            scan(&dir)
                .into_iter()
                .map(|p| (p.file, (p.arch, p.vision, p.chat_protocol)))
                .collect();
        for (file, arch, vision, protocol) in [
            (
                "Qwen4-35B-A3B-NVFP4.basalt",
                "qwen4exp",
                true,
                Some("qwen4"),
            ),
            (
                "Qwen4-35B-A3B-MXFP8.basalt",
                "qwen4exp",
                true,
                Some("qwen4"),
            ),
            // vision tower inside gguf (no mmproj section, no meta.vision)
            (
                "Mistral-5-Nano-Preview-MXFP4.basalt",
                "mistral5",
                true,
                None,
            ),
            (
                "Muse-Glimmer-1.5-30B-NVFP4.basalt",
                "museglimmer",
                true,
                None,
            ),
        ] {
            // Model packs are runtime data and are not included in source
            // releases. Check whichever local packs happen to be present.
            let Some((got_arch, got_vision, got_protocol)) = by_file.get(file) else {
                continue;
            };
            assert_eq!(got_arch.as_deref(), Some(arch), "{file}");
            assert_eq!(*got_vision, vision, "{file}");
            assert_eq!(got_protocol.as_deref(), protocol, "{file}");
        }
    }
}
