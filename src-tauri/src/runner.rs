use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize)]
pub struct CaptureOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Run a diagnostic command with a hard timeout and capture both output streams.
pub fn capture(program: &Path, args: &[String], cwd: &Path) -> std::io::Result<CaptureOutput> {
    capture_with_timeout(program, args, cwd, CAPTURE_TIMEOUT)
}

fn capture_with_timeout(
    program: &Path,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
) -> std::io::Result<CaptureOutput> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn()?;
    let status = child.wait_timeout(timeout)?;
    let Some(status) = status else {
        let _ = child.kill();
        let output = child.wait_with_output()?;
        let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !stderr.is_empty() && !stderr.ends_with('\n') {
            stderr.push('\n');
        }
        stderr.push_str(&format!(
            "diagnostic command timed out after {} seconds",
            timeout.as_secs()
        ));
        return Ok(CaptureOutput {
            code: -1,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr,
        });
    };
    let output = child.wait_with_output()?;
    Ok(CaptureOutput {
        code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

pub fn engine(basalt_dir: &Path, name: &str) -> PathBuf {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    basalt_dir.join("bin").join(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_timeout_returns_an_error_reason() {
        let (program, args) = if cfg!(windows) {
            ("cmd", vec!["/C".into(), "ping -n 3 127.0.0.1 >nul".into()])
        } else {
            ("sh", vec!["-c".into(), "sleep 1".into()])
        };
        let output = capture_with_timeout(
            Path::new(program),
            &args,
            Path::new("."),
            Duration::from_millis(50),
        )
        .unwrap();
        assert_eq!(output.code, -1);
        assert!(output.stderr.contains("timed out"));
    }

    #[test]
    fn engine_names_match_the_platform() {
        let dir = Path::new("engine");
        let name = engine(dir, "basalt");
        assert!(name.ends_with(if cfg!(windows) {
            "basalt.exe"
        } else {
            "basalt"
        }));
    }
}
