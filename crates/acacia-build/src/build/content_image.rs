use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_app::SettingsScope;
use acacia_fs::{walk_files, WalkOptions};
use acacia_loader::ContentImageBuilder;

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

pub(super) fn write_content_image(
    data_dir: &Path,
    out: &Path,
) -> Result<ContentImageSummary, BuildError> {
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
        let relative = path.strip_prefix(data_dir).map_err(|error| {
            BuildError::Other(format!(
                "content image entry {} is outside {}: {error}",
                path.display(),
                data_dir.display()
            ))
        })?;
        entries.push(ContentEntry {
            path: image_path(relative),
            bytes: std::fs::read(path)?,
        });
    }
    Ok(())
}

fn image_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn atomic_write(out: &Path, bytes: &[u8]) -> Result<(), BuildError> {
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    let parent = out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = out.file_name().ok_or_else(|| {
        BuildError::Other(format!(
            "content image output has no file name: {}",
            out.display()
        ))
    })?;
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temp_path = parent.join(format!(
        ".{}.tmp-{}-{id}",
        file_name.to_string_lossy(),
        std::process::id()
    ));

    let result = (|| -> Result<(), std::io::Error> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp_path, out)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    result.map_err(BuildError::from)
}

#[cfg(test)]
mod tests {
    use acacia_loader::ContentImage;

    use super::*;

    fn write_fixture_file(data_dir: &Path, relative: &str, bytes: &[u8]) {
        let path = data_dir.join(relative);
        std::fs::create_dir_all(path.parent().expect("fixture file parent")).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn content_image_collects_runtime_settings_and_worlds_only() {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("data");
        write_fixture_file(&data_dir, "runtime.bin", b"runtime");
        write_fixture_file(&data_dir, "settings/project/render.acaciadata", b"render");
        write_fixture_file(
            &data_dir,
            "settings/project/nested/gameplay.acaciadata",
            b"gameplay",
        );
        write_fixture_file(&data_dir, "settings/player/input.acaciadata", b"input");
        write_fixture_file(&data_dir, "settings/user/editor.acaciadata", b"editor");
        write_fixture_file(&data_dir, "worlds/z.bin", b"z-world");
        write_fixture_file(&data_dir, "worlds/nested/a.bin", b"a-world");
        write_fixture_file(&data_dir, "catalog.bin", b"catalog");
        write_fixture_file(&data_dir, "groups/base.group", b"group");
        write_fixture_file(&data_dir, "plugins/libgame.dylib", b"plugin");
        write_fixture_file(&data_dir, "other.bin", b"other");

        let entries = collect_content_entries(&data_dir).unwrap();

        assert_eq!(entries.runtime, b"runtime");
        assert_eq!(
            entries
                .settings
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            [
                "settings/player/input.acaciadata",
                "settings/project/nested/gameplay.acaciadata",
                "settings/project/render.acaciadata",
            ]
        );
        assert_eq!(
            entries
                .worlds
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["worlds/nested/a.bin", "worlds/z.bin"]
        );
    }

    #[test]
    fn content_image_round_trips_through_the_loader_reader() {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("data");
        let out = data_dir.join("content.image");
        write_fixture_file(&data_dir, "runtime.bin", b"runtime-manifest");
        write_fixture_file(
            &data_dir,
            "settings/project/render.acaciadata",
            b"render-settings",
        );
        write_fixture_file(&data_dir, "worlds/main.bin", b"main-world");

        let summary = write_content_image(&data_dir, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let image = ContentImage::from_bytes(&bytes).unwrap();

        assert_eq!(summary.entries, 3);
        assert_eq!(summary.bytes, bytes.len() as u64);
        assert_eq!(image.runtime_bytes(), b"runtime-manifest");
        assert_eq!(
            image.setting("settings/project/render.acaciadata"),
            Some(b"render-settings".as_slice())
        );
        assert_eq!(
            image.node("worlds/main.bin"),
            Some(b"main-world".as_slice())
        );
    }

    #[test]
    fn content_image_requires_runtime_bin() {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let expected = data_dir.join("runtime.bin");

        let error = collect_content_entries(&data_dir).unwrap_err();

        assert!(matches!(
            error,
            BuildError::ContentImageRuntimeMissing { path } if path == expected
        ));
    }
}
