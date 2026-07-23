use std::path::{Component, Path};

pub(super) fn validate_scoped_path(path: &Path, asset_root: &Path) -> Result<(), &'static str> {
    if path.as_os_str().is_empty() {
        return Err("path is empty");
    }
    if !is_normalized(path) {
        return Err("path is not lexically normalized");
    }
    if !is_normalized(asset_root) {
        return Err("asset root is not lexically normalized");
    }
    if path.is_absolute() != asset_root.is_absolute() || path.strip_prefix(asset_root).is_err() {
        return Err("path is outside the asset root");
    }
    Ok(())
}

fn is_normalized(path: &Path) -> bool {
    !path
        .components()
        .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
}
