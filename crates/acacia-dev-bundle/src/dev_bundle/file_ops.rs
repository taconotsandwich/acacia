use std::{fs, path::Path};

pub(super) fn remove_dir_if_exists(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|err| format!("remove {}: {err}", path.display()))?;
    }
    Ok(())
}

pub(super) fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
    }
    Ok(())
}

pub(super) fn write_text_file(path: &Path, text: &str) -> Result<(), String> {
    ensure_parent(path)?;
    fs::write(path, text).map_err(|err| format!("write {}: {err}", path.display()))
}

pub(super) fn copy_file_to_dir(source: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("create {}: {err}", dest_dir.display()))?;
    let file_name = source
        .file_name()
        .ok_or_else(|| format!("missing file name for {}", source.display()))?;
    let dest = dest_dir.join(file_name);
    fs::copy(source, &dest)
        .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))?;
    Ok(())
}

pub(super) fn copy_dir_contents(source_dir: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("create {}: {err}", dest_dir.display()))?;
    for entry in
        fs::read_dir(source_dir).map_err(|err| format!("read {}: {err}", source_dir.display()))?
    {
        let entry = entry.map_err(|err| format!("read {} entry: {err}", source_dir.display()))?;
        let source = entry.path();
        let dest = dest_dir.join(entry.file_name());
        if source.is_dir() {
            copy_dir_recursive(&source, &dest)?;
        } else {
            fs::copy(&source, &dest)
                .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(source_dir: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("create {}: {err}", dest_dir.display()))?;
    for entry in
        fs::read_dir(source_dir).map_err(|err| format!("read {}: {err}", source_dir.display()))?
    {
        let entry = entry.map_err(|err| format!("read {} entry: {err}", source_dir.display()))?;
        let source = entry.path();
        let dest = dest_dir.join(entry.file_name());
        if source.is_dir() {
            copy_dir_recursive(&source, &dest)?;
        } else {
            fs::copy(&source, &dest)
                .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))?;
        }
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn symlink_file_replace(source: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() || dest.is_symlink() {
        fs::remove_file(dest).map_err(|err| format!("remove {}: {err}", dest.display()))?;
    }
    std::os::unix::fs::symlink(source, dest)
        .map_err(|err| format!("symlink {} to {}: {err}", dest.display(), source.display()))
}

#[cfg(not(unix))]
pub(super) fn symlink_file_replace(source: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        fs::remove_file(dest).map_err(|err| format!("remove {}: {err}", dest.display()))?;
    }
    fs::copy(source, dest)
        .map(|_| ())
        .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))
}

#[cfg(unix)]
pub(super) fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)
        .map_err(|err| format!("metadata {}: {err}", path.display()))?
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)
        .map_err(|err| format!("chmod +x {}: {err}", path.display()))
}

#[cfg(not(unix))]
pub(super) fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}
