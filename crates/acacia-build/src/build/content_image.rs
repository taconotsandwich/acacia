use std::path::Path;

use acacia_app::SettingsScope;
use acacia_fs::{WalkOptions, walk_files};
use acacia_loader::ContentImageBuilder;
use camino::Utf8Path;

use crate::error::BuildError;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct ContentEntry {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct ContentEntries {
    pub runtime: Vec<u8>,
    pub settings: Vec<ContentEntry>,
    pub worlds: Vec<ContentEntry>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ContentImageSummary {
    pub entries: usize,
    pub bytes: u64,
}

pub(super) fn collect_content_entries(data_dir: &Path) -> Result<ContentEntries, BuildError> {
    let runtime_path = data_dir.join("runtime.bin");
    if !runtime_path.is_file() {
        return Err(BuildError::ContentImageRuntimeMissing { path: runtime_path });
    }

    let mut settings = Vec::new();
    for scope in SettingsScope::RUNTIME {
        collect_files(
            data_dir,
            &data_dir.join("settings").join(scope.directory_name()),
            "acaciadata",
            &mut settings,
        )?;
    }
    settings.sort_by(|left, right| left.path.cmp(&right.path));

    let mut worlds = Vec::new();
    collect_files(data_dir, &data_dir.join("worlds"), "bin", &mut worlds)?;
    worlds.sort_by(|left, right| left.path.cmp(&right.path));

    Ok(ContentEntries {
        runtime: std::fs::read(runtime_path)?,
        settings,
        worlds,
    })
}

pub(super) fn write_content_image(data_dir: &Path, out: &Path) -> Result<ContentImageSummary, BuildError> {
    let entries = collect_content_entries(data_dir)?;
    let entry_count = 1 + entries.settings.len() + entries.worlds.len();
    let mut builder = ContentImageBuilder::new(entries.runtime);
    for entry in entries.settings {
        builder.add_setting(entry.path, entry.bytes)?;
    }
    for entry in entries.worlds {
        builder.add_node(entry.path, entry.bytes)?;
    }
    let image = builder.encode()?;
    atomic_write(out, &image)?;
    Ok(ContentImageSummary {
        entries: entry_count,
        bytes: image.len() as u64,
    })
}

fn collect_files(
    data_dir: &Path,
    root: &Path,
    extension: &str,
    entries: &mut Vec<ContentEntry>,
) -> Result<(), BuildError> {
    if !root.is_dir() {
        return Ok(());
    }
    for path in walk_files(root, WalkOptions::default())? {
        if path.extension().and_then(|value| value.to_str()) != Some(extension) {
            continue;
        }
        let relative = path.strip_prefix(data_dir).map_err(|source| {
            crate::error::AssetBuildError::ContentImageEntryOutsideDataDir {
                path: path.clone(),
                data_dir: data_dir.to_path_buf(),
                source,
            }
        })?;
        entries.push(ContentEntry {
            path: image_path(relative)?,
            bytes: std::fs::read(path)?,
        });
    }
    Ok(())
}

fn image_path(path: &Path) -> Result<String, BuildError> {
    let path =
        Utf8Path::from_path(path).ok_or_else(|| crate::error::AssetBuildError::NonUtf8ContentImageEntryPath {
            path: path.to_path_buf(),
        })?;
    Ok(path.as_str().replace('\\', "/"))
}

fn atomic_write(out: &Path, bytes: &[u8]) -> Result<(), BuildError> {
    acacia_paths::durable_fs::atomic_write(out, bytes).map_err(BuildError::from)
}

#[cfg(test)]
#[path = "../tests/build/content_image/mod.rs"]
mod tests;
