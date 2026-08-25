use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

mod android;
mod bare;
mod desktop;
mod ios;

pub use android::{bundle_android, resolve_android_sdk};
pub use bare::bundle_bare;
pub use desktop::{bundle_linux, bundle_macos, bundle_windows};
pub use ios::bundle_ios;

fn executable_parent_payload(executable: &Path) -> PathBuf {
    executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

fn copy_optional_dir(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    if !src.exists() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn replace_bundle_dir(
    output_dir: &Path,
    bundle_name: &str,
    populate: impl FnOnce(&Path) -> Result<(), std::io::Error>,
) -> Result<(), std::io::Error> {
    static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

    std::fs::create_dir_all(output_dir)?;
    let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
    let unique = format!("{}-{id}", std::process::id());
    let staging = output_dir.join(format!(".{bundle_name}.staging-{unique}"));
    let backup = output_dir.join(format!(".{bundle_name}.backup-{unique}"));
    let destination = output_dir.join(bundle_name);

    std::fs::create_dir(&staging)?;
    if let Err(error) = populate(&staging) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }

    let had_previous = destination.exists();
    if had_previous {
        if let Err(error) = std::fs::rename(&destination, &backup) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    }
    if let Err(error) = std::fs::rename(&staging, &destination) {
        if had_previous {
            if let Err(restore_error) = std::fs::rename(&backup, &destination) {
                return Err(std::io::Error::new(
                    restore_error.kind(),
                    format!(
                        "failed to install bundle ({error}) and restore the previous bundle: {restore_error}"
                    ),
                ));
            }
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    if had_previous {
        std::fs::remove_dir_all(backup)?;
    }
    Ok(())
}

fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    if !dir.exists() {
        return Ok(files);
    }
    collect_files_inner(dir, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

fn find_named_or_ext(dir: &Path, name: &str, ext: &str) -> Option<PathBuf> {
    let files = collect_files(dir).ok()?;
    files
        .iter()
        .find(|path| path.file_name().and_then(|value| value.to_str()) == Some(name))
        .cloned()
        .or_else(|| {
            files
                .into_iter()
                .find(|path| path.extension().and_then(|value| value.to_str()) == Some(ext))
        })
}

pub fn sanitize_identifier(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "game".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
#[path = "tests/bundle/mod.rs"]
mod tests;
