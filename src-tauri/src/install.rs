use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub type LogBuf = Arc<Mutex<VecDeque<String>>>;

pub fn new_log_buf() -> LogBuf {
    Arc::new(Mutex::new(VecDeque::new()))
}

pub fn push_line(buf: &LogBuf, line: String) {
    let mut b = crate::sync::lock_recover(buf);
    b.push_back(line);
    while b.len() > 2000 {
        b.pop_front();
    }
}

/// Attach a child and its descendants to the app-wide Windows job object.
/// On other platforms this is a no-op; the application targets Windows x64.
pub fn attach_to_job(child: &Child, program: &str, buf: &LogBuf) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        if let Err(e) = unsafe { crate::job::assign(child.as_raw_handle()) } {
            push_line(buf, format!("could not attach {program} to app job: {e}"));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (child, program, buf);
    }
}

/// Spawn a process with CREATE_NO_WINDOW (no console) and pump its output into the log buffer.
pub fn spawn_logged(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    buf: LogBuf,
) -> std::io::Result<Child> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(c) = cwd {
        cmd.current_dir(c);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Tie the child to the app's lifetime: a hard kill of the station must
    // take basalt (and any helper) down with it. Assign right after spawn so
    // the child cannot fork descendants that escape the job.
    attach_to_job(&child, program, &buf);
    if let Some(o) = child.stdout.take() {
        let b = buf.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(o).lines().map_while(Result::ok) {
                push_line(&b, line);
            }
        });
    }
    if let Some(e) = child.stderr.take() {
        let b = buf.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                push_line(&b, line);
            }
        });
    }
    Ok(child)
}

/// Run a program to completion; returns its exit code.
pub fn run_code(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    buf: LogBuf,
) -> std::io::Result<i32> {
    let mut child = spawn_logged(program, args, cwd, buf)?;
    Ok(child.wait()?.code().unwrap_or(-1))
}

/// Basalt's Python env: the archive ships pyproject/uv.lock, `uv sync` makes .venv.
pub fn ensure_venv(basalt_dir: &Path, buf: LogBuf) -> std::io::Result<()> {
    let venv = basalt_dir.join(".venv");
    // Updates can change pyproject.toml/uv.lock even when an older .venv
    // already exists, so always reconcile it with the installed archive.
    push_line(&buf, "syncing .venv (uv sync)...".into());
    let args: Vec<String> = ["sync"].iter().map(|s| s.to_string()).collect();
    let code = run_code("uv", &args, Some(basalt_dir), buf)?;
    if code != 0 {
        return Err(std::io::Error::other(format!(
            "uv sync exited with {code}; Basalt environment was not created"
        )));
    }
    if !venv.join("pyvenv.cfg").is_file() {
        return Err(std::io::Error::other(
            "uv sync finished without creating .venv/pyvenv.cfg",
        ));
    }
    Ok(())
}

/// Validate a ZIP entry before joining it to the extraction directory.
/// ZIP names always use `/`; rejecting backslashes also covers Windows
/// drive/UNC paths and alternate-data-stream syntax.
fn safe_archive_path(name: &str) -> std::io::Result<PathBuf> {
    if name.is_empty()
        || name.contains('\0')
        || name.contains('\\')
        || name.contains(':')
        || name.starts_with('/')
    {
        return Err(std::io::Error::other(format!(
            "unsafe archive path: {name}"
        )));
    }
    let without_trailing_slash = name.strip_suffix('/').unwrap_or(name);
    if without_trailing_slash.is_empty()
        || without_trailing_slash
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(std::io::Error::other(format!(
            "unsafe archive path: {name}"
        )));
    }
    let path = Path::new(name);
    if path
        .components()
        .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(std::io::Error::other(format!(
            "unsafe archive path: {name}"
        )));
    }
    Ok(path.to_path_buf())
}

/// Unpack a release archive into a temp dir and merge it into the basalt folder
/// (models/ and other local files survive: robocopy never deletes extras).
pub fn extract_release(zip: &Path, basalt_dir: &Path, buf: LogBuf) -> std::io::Result<()> {
    const MAX_ENTRIES: usize = 100_000;
    const MAX_UNCOMPRESSED: u64 = 8 * 1024 * 1024 * 1024;

    let temp_dir = tempfile::tempdir()?;
    let tmp = temp_dir.path().to_path_buf();
    let file = std::fs::File::open(zip)?;
    let mut archive = zip::ZipArchive::new(file).map_err(std::io::Error::other)?;
    let mut total_written = 0_u64;
    for index in 0..archive.len() {
        if index >= MAX_ENTRIES {
            return Err(std::io::Error::other("archive has too many entries"));
        }
        let mut entry = archive.by_index(index).map_err(std::io::Error::other)?;
        let entry_name = entry.name().map_err(std::io::Error::other)?;
        let relative = safe_archive_path(entry_name.as_ref())?;
        let output = tmp.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&output)?;
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(std::io::Error::other("archive contains a symlink"));
        }
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut output_file = std::fs::File::create(&output)?;
        let written = std::io::copy(&mut entry, &mut output_file)?;
        total_written = total_written
            .checked_add(written)
            .ok_or_else(|| std::io::Error::other("archive is too large"))?;
        if total_written > MAX_UNCOMPRESSED {
            return Err(std::io::Error::other("archive is too large"));
        }
    }

    // Basalt archives have one top-level directory. Do not silently choose
    // an arbitrary directory if an archive contains extra top-level files.
    let mut entries = std::fs::read_dir(&tmp)?;
    let first = entries.next().transpose()?;
    let second = entries.next();
    let inner = match (first, second) {
        (Some(entry), None) if entry.path().is_dir() => entry.path(),
        _ => {
            return Err(std::io::Error::other(
                "archive must contain exactly one top-level folder",
            ))
        }
    };
    let args: Vec<String> = [
        inner.display().to_string(),
        basalt_dir.display().to_string(),
        "/E".into(),
        "/NFL".into(),
        "/NDL".into(),
        "/NJH".into(),
        "/NJS".into(),
    ]
    .to_vec();
    let code = run_code("robocopy", &args, None, buf)?;
    if code >= 8 {
        return Err(std::io::Error::other(format!("robocopy exit {code}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{safe_archive_path, Path};

    #[cfg(windows)]
    fn write_archive(path: &Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;

        let file = std::fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        for (name, contents) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn extract_release_reads_a_single_root_archive() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("release.zip");
        write_archive(&archive, &[("basalt-test/bin/basalt.exe", b"test")]);
        let destination = temp.path().join("installed");
        super::extract_release(&archive, &destination, super::new_log_buf()).unwrap();
        assert_eq!(
            std::fs::read(destination.join("bin/basalt.exe")).unwrap(),
            b"test"
        );
    }

    #[cfg(windows)]
    #[test]
    fn extract_release_rejects_traversal_entries() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("release.zip");
        write_archive(&archive, &[("../escape", b"bad")]);
        let destination = temp.path().join("installed");
        let error =
            super::extract_release(&archive, &destination, super::new_log_buf()).unwrap_err();
        assert!(error.to_string().contains("unsafe archive path"));
    }

    #[test]
    fn archive_paths_reject_traversal_and_windows_prefixes() {
        for name in [
            "../escape",
            "/tmp/escape",
            "C:/escape",
            "folder\\escape",
            "folder/../../escape",
            "folder/./file",
        ] {
            assert!(safe_archive_path(name).is_err(), "accepted {name}");
        }
        assert_eq!(
            safe_archive_path("basalt/bin/basalt.exe").unwrap(),
            Path::new("basalt/bin/basalt.exe")
        );
    }
}
