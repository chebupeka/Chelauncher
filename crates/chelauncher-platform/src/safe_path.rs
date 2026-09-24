use std::path::{Component, Path, PathBuf};

use chelauncher_domain::{DomainError, Result};

/// Joins an untrusted archive path to a trusted root without touching the filesystem.
/// Absolute paths, prefixes, parent traversal, empty paths and NUL bytes are rejected.
pub fn checked_join(root: &Path, untrusted: &Path) -> Result<PathBuf> {
    if untrusted.as_os_str().is_empty() || untrusted.to_string_lossy().contains('\0') {
        return Err(invalid_path(untrusted));
    }

    let mut relative = PathBuf::new();
    for component in untrusted.components() {
        match component {
            Component::Normal(segment) => relative.push(segment),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(invalid_path(untrusted));
            }
        }
    }

    if relative.as_os_str().is_empty() {
        return Err(invalid_path(untrusted));
    }
    Ok(root.join(relative))
}

fn invalid_path(path: &Path) -> DomainError {
    DomainError::InvalidInput {
        field: "archiveEntryPath",
        reason: format!("unsafe path: {}", path.to_string_lossy()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn accepts_normal_nested_path() {
        assert_eq!(
            checked_join(Path::new("C:/stage"), Path::new("overrides/config/a.toml")).unwrap(),
            Path::new("C:/stage/overrides/config/a.toml")
        );
    }

    #[test]
    fn rejects_parent_traversal() {
        assert!(checked_join(Path::new("C:/stage"), Path::new("../../escape.jar")).is_err());
    }

    #[test]
    fn rejects_absolute_and_windows_prefixes() {
        assert!(checked_join(Path::new("C:/stage"), Path::new("C:\\escape.jar")).is_err());
        assert!(checked_join(Path::new("C:/stage"), Path::new("/escape.jar")).is_err());
    }
}
