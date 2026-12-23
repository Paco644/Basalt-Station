//! CUDA 13 cuBLAS provisioning.
//!
//! `basalt serve` loads `cublas64_13.dll` / `cublasLt64_13.dll` (cuBLAS 13)
//! from beside `basalt.exe` or from a PATH directory. A machine with an
//! NVIDIA GPU but no CUDA Toolkit installed therefore fails with
//! "cuBLAS 13 did not load" even though the engine itself installed fine.
//! This module makes first-run setup (and every engine install) check for
//! those two DLLs and fetch them if they are missing, instead of leaving
//! the user to install the CUDA Toolkit by hand. So this module downloads
//! and silently installs the pinned CUDA Toolkit 13 on first run when the
//! DLLs are missing, and does nothing when they are already there.

use crate::{install, runner};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const CUBLAS_DLL: &str = "cublas64_13.dll";
pub const CUBLASLT_DLL: &str = "cublasLt64_13.dll";

/// Pinned CUDA Toolkit. Verified against developer.download.nvidia.com.
pub const CUDA_VERSION: &str = "13.5.1";
pub const CUDA_INSTALLER_URL: &str =
    "https://developer.download.nvidia.com/compute/cuda/13.5.1/local_installers/cuda_13.5.1_windows_x86_64.exe";

fn both_dlls_in(dir: &Path) -> bool {
    dir.join(CUBLAS_DLL).is_file() && dir.join(CUBLASLT_DLL).is_file()
}

/// True when both DLLs can be found where `basalt.exe` looks for them:
/// beside the executable, in a PATH directory, or in a CUDA 13 Toolkit
/// `bin` folder under Program Files.
pub fn cublas_present(basalt_dir: &Path) -> bool {
    let exe_dir = runner::engine(basalt_dir, "basalt")
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| basalt_dir.to_path_buf());
    if both_dlls_in(&exe_dir) || both_dlls_in(&exe_dir.join("x64")) {
        return true;
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if both_dlls_in(&dir) {
                return true;
            }
        }
    }
    #[cfg(windows)]
    {
        for root in [
            std::env::var_os("ProgramFiles").map(PathBuf::from),
            std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        ]
        .into_iter()
        .flatten()
        {
            let cuda_root = root.join("NVIDIA GPU Computing Toolkit").join("CUDA");
            if let Ok(entries) = std::fs::read_dir(&cuda_root) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if name.to_string_lossy().starts_with("v13")
                        && both_dlls_in(&entry.path().join("bin"))
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Download `url` to `destination`, reporting progress in the 5..45%
/// band of the setup dialog while doing so. Without this the first
/// setup looked stuck at 0% for the whole (~2 GB) Toolkit download.
fn download_blocking(
    url: &str,
    destination: &Path,
    progress: Option<&crate::release::Progress>,
) -> std::io::Result<()> {
    let mut response = reqwest::blocking::Client::new()
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-studio")
        .send()
        .map_err(std::io::Error::other)?
        .error_for_status()
        .map_err(std::io::Error::other)?;
    let total = response.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(destination)?;
    let mut got: u64 = 0;
    let mut buffer = [0u8; 64 * 1024];
    while let Ok(read) = response.read(&mut buffer) {
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        got += read as u64;
        if total > 0 {
            if let Some(progress) = progress {
                if let Ok(mut guard) = progress.lock() {
                    *guard = Some((
                        format!(
                            "downloading CUDA Toolkit 13 ({:.0}%)",
                            got as f64 / total as f64 * 100.0
                        ),
                        5.0 + 40.0 * (got as f64 / total as f64) as f32,
                    ));
                }
            }
        }
    }
    file.flush()?;
    Ok(())
}

fn install_toolkit(
    buf: &install::LogBuf,
    progress: Option<&crate::release::Progress>,
) -> std::io::Result<bool> {
    install::push_line(
        buf,
        format!("installing CUDA Toolkit {CUDA_VERSION} (silent, may prompt for admin)..."),
    );
    let temp = tempfile::tempdir()?;
    let installer = temp
        .path()
        .join(format!("cuda_{CUDA_VERSION}_windows_x86_64.exe"));
    download_blocking(CUDA_INSTALLER_URL, &installer, progress)?;
    // Keep the downloaded installer out of the temp dir's lifetime: run it
    // before the guard drops. `-s` = silent; the Toolkit's bin folder is
    // added to PATH by the installer itself.
    let code = install::run_code(
        installer.display().to_string().as_str(),
        &["-s".to_string()],
        None,
        buf.clone(),
    )?;
    install::push_line(buf, format!("CUDA Toolkit installer exited with {code}"));
    Ok(code == 0)
}

/// Install the CUDA Toolkit 13 if cuBLAS 13 is not already available.
/// No-op when present. Returns Ok(true) when the DLLs are usable
/// afterwards. Best-effort callers log the error and continue: the engine
/// itself is still installed and a retry / manual Toolkit install fixes it.
///
/// Called at the very beginning of engine installation (setup_basalt /
/// install_basalt_release), before the engine is downloaded or unpacked,
/// so `basalt.exe` does not need to exist yet.
pub fn ensure_toolkit(
    basalt_dir: &Path,
    buf: install::LogBuf,
    progress: Option<&crate::release::Progress>,
) -> std::io::Result<bool> {
    if cublas_present(basalt_dir) {
        install::push_line(&buf, "CUDA 13 cuBLAS DLLs found".into());
        return Ok(true);
    }
    install::push_line(
        &buf,
        "CUDA Toolkit 13 not found (no cuBLAS 13 DLLs) - installing it...".into(),
    );
    if install_toolkit(&buf, progress)? && cublas_present(basalt_dir) {
        return Ok(true);
    }
    Err(std::io::Error::other(
        "cuBLAS 13 still missing after install attempt: install the CUDA 13 Toolkit from https://developer.nvidia.com/cuda-downloads and restart Basalt Studio",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_requires_both_dlls() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!both_dlls_in(temp.path()));
        std::fs::write(temp.path().join(CUBLAS_DLL), b"").unwrap();
        assert!(!both_dlls_in(temp.path()));
        std::fs::write(temp.path().join(CUBLASLT_DLL), b"").unwrap();
        assert!(both_dlls_in(temp.path()));
    }

    #[test]
    fn installer_url_matches_pinned_version() {
        assert!(CUDA_INSTALLER_URL.contains(&format!("cuda_{CUDA_VERSION}_windows_x86_64.exe")));
        assert!(CUDA_INSTALLER_URL.contains(&format!("/{CUDA_VERSION}/local_installers/")));
    }
}
