use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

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
    if path.is_absolute() != asset_root.is_absolute() {
        return Err("path is outside the asset root");
    }
    if path.is_absolute() {
        if let (Ok(canonical_root), Some(canonical_path)) = (
            std::fs::canonicalize(asset_root),
            resolve_from_existing_ancestor(path),
        ) {
            return canonical_path
                .starts_with(canonical_root)
                .then_some(())
                .ok_or("path is outside the asset root");
        }
    }
    if path.strip_prefix(asset_root).is_err() {
        return Err("path is outside the asset root");
    }
    Ok(())
}

fn is_normalized(path: &Path) -> bool {
    !path
        .components()
        .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
}

fn resolve_from_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut ancestor = path;
    let mut suffix = Vec::<OsString>::new();
    loop {
        if let Ok(mut resolved) = std::fs::canonicalize(ancestor) {
            for component in suffix.iter().rev() {
                resolved.push(component);
            }
            return Some(resolved);
        }
        suffix.push(ancestor.file_name()?.to_owned());
        ancestor = ancestor.parent()?;
    }
}
