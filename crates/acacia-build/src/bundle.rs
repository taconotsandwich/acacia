use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_fs::{WalkOptions, walk_files};

mod android;
mod apple;
mod bare;
mod desktop;
mod ios;
mod mobile;

pub use android::{GRADLE_WRAPPER, bundle_android, resolve_android_sdk};
pub use bare::bundle_bare;
pub use desktop::{bundle_linux, bundle_macos, bundle_windows};
pub use ios::bundle_ios;
pub use mobile::assemble_mobile_application;

fn executable_parent_payload(executable: &Path) -> PathBuf {
    executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

fn replace_bundle_dir<E: From<std::io::Error>>(
    output_dir: &Path,
    bundle_name: &str,
    populate: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<(), E> {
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
            return Err(error.into());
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
                ).into());
            }
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error.into());
    }
    if had_previous {
        std::fs::remove_dir_all(backup)?;
    }
    Ok(())
}

fn find_named_or_ext(dir: &Path, name: &str, ext: &str) -> Option<PathBuf> {
    let files = walk_files(dir, WalkOptions::default().missing_dir_empty()).ok()?;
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

pub(crate) fn identifier_suffix(value: &str, project_tests: bool) -> String {
    let mut identifier = sanitize_identifier(value);
    if project_tests {
        identifier.push_str(".acaciatests");
    }
    identifier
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
