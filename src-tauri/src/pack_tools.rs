use crate::{models, presets, validation};
use std::path::{Path, PathBuf};

fn pack_path(file: &str) -> Result<PathBuf, String> {
    if !validation::valid_basalt_path(file) {
        return Err("invalid .basalt path".into());
    }
    let path = presets::models_dir().join(file);
    if !path.is_file() {
        return Err("model pack not found".into());
    }
    Ok(path)
}

fn part_stem(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let (base, part) = stem.rsplit_once('-')?;
    if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(base.to_string())
}

fn pack_files(pack: &Path) -> Vec<PathBuf> {
    let mut files = vec![pack.to_path_buf()];
    let Some(base) = part_stem(pack) else {
        return files;
    };
    let Some(parent) = pack.parent() else {
        return files;
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == pack
            || !path.is_file()
            || !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("basalt"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some((prefix, part)) = stem.rsplit_once('-') else {
            continue;
        };
        if prefix == base && !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
            files.push(path);
        }
    }
    files
}

#[tauri::command]
pub fn delete_pack(file: String) -> Result<(), String> {
    let pack = pack_path(&file)?;
    for path in pack_files(&pack) {
        std::fs::remove_file(&path)
            .map_err(|error| format!("could not delete {}: {error}", path.display()))?;
    }
    let remaining = models::scan_cached(&presets::models_dir(), true);
    let keep = remaining
        .iter()
        .map(|pack| pack.file.clone())
        .collect::<Vec<_>>();
    if let Ok(conn) = crate::db::open() {
        crate::db::installed_prune(&conn, &keep).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn open_models_folder() -> Result<(), String> {
    let path = presets::models_dir();
    std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    #[cfg(windows)]
    std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(&path)
        .spawn()
        .map_err(|error| error.to_string())?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_a_part_removes_only_its_pack_family() {
        let temp = tempfile::tempdir().unwrap();
        for name in [
            "model-01.basalt",
            "model-02.basalt",
            "model-03.basalt",
            "other-01.basalt",
            "model.basalt",
        ] {
            std::fs::write(temp.path().join(name), b"pack").unwrap();
        }
        let mut names = pack_files(&temp.path().join("model-02.basalt"))
            .into_iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(
            names,
            ["model-01.basalt", "model-02.basalt", "model-03.basalt"]
        );
    }
}
