use std::path::{Component, Path};

/// Hugging Face repository IDs contain exactly two ASCII components.
pub fn valid_repo_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(author), Some(name), None)
            if valid_repo_part(author) && valid_repo_part(name)
    )
}

/// Validate a relative path without allowing absolute paths, drive prefixes,
/// backslashes, or parent components. Nested model paths are supported.
pub fn valid_basalt_path(path: &str) -> bool {
    if path.is_empty() || path.contains(['\\', ':', '\0']) {
        return false;
    }
    let path = Path::new(path);
    if !path
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return false;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("basalt"))
}

/// Preset names become `<name>.json`; they must be a single safe file name.
pub fn valid_preset_name(name: &str) -> bool {
    if name.trim().is_empty()
        || name == "."
        || name == ".."
        || name.chars().any(char::is_control)
        || name.contains(['/', '\\', ':', '\0'])
    {
        return false;
    }
    Path::new(name)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_their_roots() {
        assert!(valid_basalt_path("pack.basalt"));
        assert!(valid_basalt_path("nested/pack.BASALT"));
        assert!(!valid_basalt_path("../pack.basalt"));
        assert!(!valid_basalt_path("nested/../../pack.basalt"));
        assert!(!valid_basalt_path("..\\pack.basalt"));
        assert!(!valid_basalt_path("C:\\pack.basalt"));
        assert!(!valid_basalt_path("/tmp/pack.basalt"));
        assert!(!valid_basalt_path("pack.gguf"));
    }

    #[test]
    fn preset_names_are_single_file_names() {
        assert!(valid_preset_name("My config"));
        assert!(valid_preset_name("config.v2"));
        assert!(!valid_preset_name(""));
        assert!(!valid_preset_name("../config"));
        assert!(!valid_preset_name("nested/config"));
        assert!(!valid_preset_name("C:\\config"));
        assert!(!valid_preset_name("bad\nname"));
    }

    #[test]
    fn repositories_have_exactly_two_safe_components() {
        assert!(valid_repo("author/model"));
        assert!(valid_repo_part("author-name_1.2"));
        assert!(!valid_repo("author/model/extra"));
        assert!(!valid_repo("../model"));
        assert!(!valid_repo("author\\model"));
        assert!(!valid_repo("author//model"));
    }
}
