//! Basalt release fetching and verified installation metadata.
//!
//! Each engine adapter supplies a release source. The station verifies the
//! repository, tag, asset name, URL, and GitHub SHA-256 before downloading.

use crate::engine::{
    adapter_for_variant, AssetPattern, EngineVariant, EnvironmentKind, ReleaseSource,
};
use sha2::Digest;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub type Progress = Arc<Mutex<Option<(String, f32)>>>;

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct State {
    pub basalt_version: String,
    #[serde(default)]
    pub basalt_repo: String,
    #[serde(default)]
    pub basalt_variant: String,
    #[serde(default)]
    pub basalt_environment: String,
    #[serde(default)]
    pub basalt_asset: String,
}

pub fn load_state() -> std::io::Result<State> {
    let text = match std::fs::read_to_string(crate::presets::state_file()) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(State::default());
        }
        Err(error) => return Err(error),
    };
    serde_json::from_str(&text).map_err(std::io::Error::other)
}

pub fn save_state(s: &State) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    std::fs::write(crate::presets::state_file(), json)
}

pub fn state_for_target(target: &ReleaseTarget) -> State {
    State {
        basalt_version: target.tag.clone(),
        basalt_repo: target.repository.clone(),
        basalt_variant: target.variant.label().to_ascii_lowercase(),
        basalt_environment: target.environment.as_str().to_string(),
        basalt_asset: target.asset_name.clone(),
    }
}

/// The original pinned Blackwell release remains the offline fallback.
pub const BASALT_VERSION: &str = "v0.10.0";
pub const BASALT_VERSION_SHA256: &str =
    "sha256:4b73a23ae413702caa71bf60c27fcbc089a5cdb1756b135b4dc9d1ab848a19b6";

pub fn release_url(tag: &str) -> String {
    format!(
        "https://github.com/jesdga95/basalt/releases/download/{tag}/basalt-{tag}-windows-x64.zip"
    )
}

pub fn pinned_target() -> ReleaseTarget {
    let source = source_for_variant(EngineVariant::Blackwell);
    ReleaseTarget {
        tag: BASALT_VERSION.to_string(),
        url: release_url(BASALT_VERSION),
        installed: String::new(),
        sha256: BASALT_VERSION_SHA256.to_string(),
        repository: source.repository.to_string(),
        variant: EngineVariant::Blackwell,
        environment: source.environment,
        asset_name: windows_asset_name(BASALT_VERSION),
    }
}

pub fn validate_release_target(target: &ReleaseTarget) -> bool {
    if target.repository == "jesdga95/basalt" && target.variant == EngineVariant::Blackwell {
        return validate_update_target(&target.tag, &target.url)
            && target.asset_name == windows_asset_name(&target.tag);
    }
    source_for_repository(&target.repository).is_some_and(|source| {
        valid_target_url(source, &target.tag, &target.asset_name, &target.url)
    })
}

pub fn source_for_variant(variant: EngineVariant) -> ReleaseSource {
    adapter_for_variant(variant)
        .map(|adapter| adapter.source())
        .unwrap_or_else(|| {
            adapter_for_variant(EngineVariant::Blackwell)
                .expect("Blackwell adapter")
                .source()
        })
}

pub fn source_for_repository(repository: &str) -> Option<ReleaseSource> {
    crate::engine::adapter_for_repository(repository).map(|adapter| adapter.source())
}

fn windows_asset_name(tag: &str) -> String {
    format!("basalt-{tag}-windows-x64.zip")
}

fn parse_sha256(value: &str) -> Option<String> {
    let digest = value.strip_prefix("sha256:").unwrap_or(value);
    (digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| digest.to_ascii_lowercase())
}

pub fn valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.contains("..")
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        && !parse_version(tag).is_empty()
}

fn valid_asset_name(source: ReleaseSource, tag: &str, name: &str) -> bool {
    match source.asset_pattern {
        AssetPattern::Canonical => name == windows_asset_name(tag),
        AssetPattern::WindowsZip => {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(".zip")
                && !lower.contains("arm64")
                && (lower.contains("windows-x64")
                    || lower.contains("win-x64")
                    || lower.contains("win64"))
        }
    }
}

fn valid_target_url(source: ReleaseSource, tag: &str, asset: &str, url: &str) -> bool {
    if !valid_tag(tag) || !valid_asset_name(source, tag, asset) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return false;
    }
    parsed.path() == format!("/{}/releases/download/{tag}/{asset}", source.repository)
}

/// Backwards-compatible validation for the original Blackwell release.
pub fn validate_update_target(tag: &str, url: &str) -> bool {
    valid_target_url(
        source_for_variant(EngineVariant::Blackwell),
        tag,
        &windows_asset_name(tag),
        url,
    )
}

fn release_asset(
    value: &serde_json::Value,
    source: ReleaseSource,
    tag: &str,
) -> Option<(String, String, String)> {
    let assets = value.get("assets")?.as_array()?;
    assets.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        if !valid_asset_name(source, tag, name) {
            return None;
        }
        let url = asset.get("browser_download_url")?.as_str()?;
        if !valid_target_url(source, tag, name, url) {
            return None;
        }
        let digest = parse_sha256(asset.get("digest")?.as_str()?)?;
        Some((url.to_string(), digest, name.to_string()))
    })
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct ReleaseTarget {
    pub tag: String,
    pub url: String,
    pub installed: String,
    pub sha256: String,
    pub repository: String,
    pub variant: EngineVariant,
    pub environment: EnvironmentKind,
    pub asset_name: String,
}

/// The existing update API name is kept for callers in the command layer.
pub type UpdateInfo = ReleaseTarget;

fn target_from_asset(
    source: ReleaseSource,
    variant: EngineVariant,
    tag: &str,
    installed: &str,
    asset: (String, String, String),
) -> ReleaseTarget {
    ReleaseTarget {
        tag: tag.to_string(),
        url: asset.0,
        installed: installed.to_string(),
        sha256: asset.1,
        repository: source.repository.to_string(),
        variant,
        environment: source.environment,
        asset_name: asset.2,
    }
}

/// `v0.10.0` -> `[0, 10, 0]`; non-numeric suffixes are ignored by this
/// numeric view. Full tags are compared below when their cores are equal.
pub fn parse_version(tag: &str) -> Vec<u64> {
    tag.trim_start_matches('v')
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .filter_map(|n| n.parse::<u64>().ok())
        .collect()
}

fn suffix_parts(tag: &str) -> Vec<String> {
    let Some((_, suffix)) = tag.split_once('-') else {
        return Vec::new();
    };
    suffix
        .split(['-', '.'])
        .map(|part| part.to_ascii_lowercase())
        .collect()
}

fn compare_suffix(candidate: &str, current: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let a = suffix_parts(candidate);
    let b = suffix_parts(current);
    match (a.is_empty(), b.is_empty()) {
        (true, false) => return Ordering::Greater, // stable after prerelease
        (false, true) => return Ordering::Less,
        (true, true) => return Ordering::Equal,
        _ => {}
    }
    for (left, right) in a.iter().zip(b.iter()) {
        let left_number = left.parse::<u64>();
        let right_number = right.parse::<u64>();
        let ordering = match (left_number, right_number) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            _ => left.cmp(right),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    a.len().cmp(&b.len())
}

/// True when `candidate` is strictly newer than `current`, including fork
/// suffixes such as `ada.2` and `ampere.6`.
pub fn version_newer(candidate: &str, current: &str) -> bool {
    let a = parse_version(candidate);
    let b = parse_version(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let left = a.get(i).copied().unwrap_or(0);
        let right = b.get(i).copied().unwrap_or(0);
        match left.cmp(&right) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    compare_suffix(candidate, current) == std::cmp::Ordering::Greater
}

pub fn update_from_release_json_for_source(
    value: &serde_json::Value,
    source: ReleaseSource,
    variant: EngineVariant,
    installed: &str,
) -> Option<ReleaseTarget> {
    let tag = value.get("tag_name")?.as_str()?;
    if !valid_tag(tag) || (!installed.is_empty() && !version_newer(tag, installed)) {
        return None;
    }
    let asset = release_asset(value, source, tag)?;
    Some(target_from_asset(source, variant, tag, installed, asset))
}

/// Backwards-compatible Blackwell update parser.
pub fn update_from_release_json(value: &serde_json::Value, installed: &str) -> Option<UpdateInfo> {
    update_from_release_json_for_source(
        value,
        source_for_variant(EngineVariant::Blackwell),
        EngineVariant::Blackwell,
        installed,
    )
}

pub async fn latest_release_for(
    client: &reqwest::Client,
    source: ReleaseSource,
    variant: EngineVariant,
    installed: &str,
) -> Result<Option<ReleaseTarget>, String> {
    let response = client
        .get(format!(
            "https://api.github.com/repos/{}/releases?per_page=100",
            source.repository
        ))
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    let releases: serde_json::Value = response.json().await.map_err(|error| error.to_string())?;
    let Some(releases) = releases.as_array() else {
        return Ok(None);
    };
    for release in releases {
        let target =
            if variant == EngineVariant::Blackwell && source.repository == "jesdga95/basalt" {
                update_from_release_json(release, installed)
            } else {
                update_from_release_json_for_source(release, source, variant, installed)
            };
        if let Some(target) = target {
            return Ok(Some(target));
        }
    }
    Ok(None)
}

pub async fn release_by_tag_for_source(
    client: &reqwest::Client,
    source: ReleaseSource,
    variant: EngineVariant,
    tag: &str,
) -> Result<ReleaseTarget, String> {
    if !valid_tag(tag) {
        return Err("invalid Basalt release tag".into());
    }
    let response = client
        .get(format!(
            "https://api.github.com/repos/{}/releases/tags/{tag}",
            source.repository
        ))
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    let value: serde_json::Value = response.json().await.map_err(|error| error.to_string())?;
    if value.get("tag_name").and_then(|value| value.as_str()) != Some(tag) {
        return Err("GitHub returned a different release tag".into());
    }
    let asset = release_asset(&value, source, tag)
        .ok_or_else(|| "release has no verified Windows x64 archive".to_string())?;
    Ok(target_from_asset(source, variant, tag, "", asset))
}

pub fn verify_sha256(path: &Path, expected: &str) -> std::io::Result<()> {
    use std::io::Read;

    let expected = parse_sha256(expected)
        .ok_or_else(|| std::io::Error::other("invalid expected SHA-256 digest"))?;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = [0_u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        return Err(std::io::Error::other(format!(
            "Basalt archive checksum mismatch (expected {expected}, got {actual})"
        )));
    }
    Ok(())
}

pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    progress: &Progress,
) -> std::io::Result<()> {
    let mut response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .send()
        .await
        .map_err(std::io::Error::other)?
        .error_for_status()
        .map_err(std::io::Error::other)?;
    let total = response.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest)?;
    let mut got: u64 = 0;
    while let Some(chunk) = response.chunk().await.map_err(std::io::Error::other)? {
        use std::io::Write;
        file.write_all(&chunk)?;
        got += chunk.len() as u64;
        if total > 0 {
            let mut progress = progress
                .lock()
                .map_err(|error| std::io::Error::other(format!("progress lock failed: {error}")))?;
            *progress = Some((
                format!(
                    "downloading {} MiB / {} MiB",
                    got / 1048576,
                    total / 1048576
                ),
                got as f32 / total as f32 * 100.0,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(version_newer("v0.10.0", "v0.9.1"));
        assert!(version_newer("v0.10.1", "v0.10.0"));
        assert!(!version_newer("v0.10.0", "v0.10.0"));
        assert!(!version_newer("v0.9.9", "v0.10.0"));
        assert!(version_newer("v1.0", "v0.99.9"));
        assert!(version_newer("v0.10.0-ada.2", "v0.10.0-ada.1"));
        assert_eq!(parse_version("v0.10.0-rc1"), vec![0, 10, 0]);
    }

    #[test]
    fn update_from_json_requires_verified_asset_metadata() {
        assert!(
            update_from_release_json(&serde_json::json!({"tag_name": "v0.11.0"}), "v0.10.0")
                .is_none()
        );
        let value = serde_json::json!({
            "tag_name": "v0.11.0",
            "assets": [{
                "name": "basalt-v0.11.0-windows-x64.zip",
                "browser_download_url": "https://github.com/jesdga95/basalt/releases/download/v0.11.0/basalt-v0.11.0-windows-x64.zip"
            }]
        });
        assert!(update_from_release_json(&value, "v0.10.0").is_none());
    }

    #[test]
    fn update_from_json_picks_windows_asset() {
        let digest = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
        let value = serde_json::json!({
            "tag_name": "v0.11.0",
            "assets": [
                {"name": "basalt-v0.11.0-linux-x64.zip", "browser_download_url": "https://example/linux.zip"},
                {"name": "basalt-v0.11.0-windows-x64.zip", "browser_download_url": "https://github.com/jesdga95/basalt/releases/download/v0.11.0/basalt-v0.11.0-windows-x64.zip", "digest": digest}
            ]
        });
        let update = update_from_release_json(&value, "v0.10.0").expect("newer");
        assert_eq!(update.url, release_url("v0.11.0"));
        assert_eq!(update.installed, "v0.10.0");
        assert_eq!(update.sha256, digest.trim_start_matches("sha256:"));
        assert!(update_from_release_json(&value, "v0.11.0").is_none());
        assert!(
            update_from_release_json(&serde_json::json!({"tag_name": "v0.11.0"}), "v0.12.0")
                .is_none()
        );
    }

    #[test]
    fn legacy_ampere_update_uses_the_official_windows_archive() {
        let source = source_for_repository(crate::engine::LEGACY_AMPERE_REPOSITORY).unwrap();
        let digest = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
        let value = serde_json::json!({
            "tag_name": "v0.10.0-ampere.1",
            "assets": [{
                "name": "basalt-v0.10.0-ampere.1-windows-x64.zip",
                "browser_download_url": "https://github.com/dunkman/Basalt-Ampere/releases/download/v0.10.0-ampere.1/basalt-v0.10.0-ampere.1-windows-x64.zip",
                "digest": digest
            }]
        });
        let target = update_from_release_json_for_source(
            &value,
            source,
            EngineVariant::Ampere,
            "v0.6.2-sm86-win64-r2",
        )
        .unwrap();
        assert_eq!(target.environment, EnvironmentKind::UvSync);
        assert_eq!(target.variant, EngineVariant::Ampere);
        assert_eq!(target.repository, "dunkman/Basalt-Ampere");
        assert_eq!(target.tag, "v0.10.0-ampere.1");
    }

    #[test]
    fn checksum_verification_rejects_changed_bytes() {
        let path = std::env::temp_dir().join(format!(
            "basalt-station-sha256-test-{}.txt",
            std::process::id()
        ));
        std::fs::write(&path, b"abc").unwrap();
        assert!(verify_sha256(
            &path,
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
        .is_ok());
        assert!(verify_sha256(
            &path,
            "sha256:0000000000000000000000000000000000000000000000000000000000000000"
        )
        .is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn update_targets_reject_untrusted_urls() {
        assert!(validate_update_target("v0.11.0", &release_url("v0.11.0")));
        assert!(!validate_update_target(
            "v0.11.0",
            "https://example/win.zip"
        ));
        assert!(!validate_update_target(
            "v0.11.0",
            "https://github.com/jesdga95/basalt/releases/download/v0.11.0/other.zip"
        ));
        assert!(!validate_update_target(
            "v0.11.0",
            &(release_url("v0.11.0") + "?x=1")
        ));
    }
}
