//! Portable build tools used by the engine installers.
//!
//! The application does not require a system Python or uv installation. A
//! pinned uv executable and uv-managed Python are kept in the app's own
//! `.runtime` and engine directories.

use crate::{install, presets, release};
use std::path::{Path, PathBuf};

const UV_VERSION: &str = "0.14.0";
const UV_URL: &str =
    "https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip";
const UV_SHA256: &str = "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f";

fn runtime_dir() -> PathBuf {
    presets::repo_root().join(".runtime")
}

fn download_blocking(url: &str, destination: &Path) -> std::io::Result<()> {
    let mut response = reqwest::blocking::Client::new()
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .send()
        .map_err(std::io::Error::other)?
        .error_for_status()
        .map_err(std::io::Error::other)?;
    let mut file = std::fs::File::create(destination)?;
    std::io::copy(&mut response, &mut file)?;
    Ok(())
}

/// Return the portable uv executable, downloading and verifying it once.
pub fn ensure_uv(buf: install::LogBuf) -> std::io::Result<PathBuf> {
    let directory = runtime_dir().join("uv");
    let executable = directory.join("uv.exe");
    let complete = directory.join(".complete");
    if executable.is_file() && complete.is_file() {
        return Ok(executable);
    }
    std::fs::create_dir_all(&directory)?;
    let temp = tempfile::tempdir()?;
    let archive = temp.path().join("uv.zip");
    install::push_line(&buf, format!("downloading portable uv {UV_VERSION}..."));
    download_blocking(UV_URL, &archive)?;
    release::verify_sha256(&archive, UV_SHA256)?;
    install::extract_release(&archive, &directory, buf)?;
    if !executable.is_file() {
        return Err(std::io::Error::other(
            "portable uv archive did not contain uv.exe",
        ));
    }
    std::fs::write(complete, UV_VERSION)?;
    Ok(executable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_is_inside_the_station_data_root() {
        assert!(runtime_dir().starts_with(presets::repo_root()));
    }
}
