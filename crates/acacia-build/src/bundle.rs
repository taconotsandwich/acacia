use std::path::{Path, PathBuf};

mod android;
mod desktop;
mod ios;

pub use android::{bundle_android, resolve_android_sdk};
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
