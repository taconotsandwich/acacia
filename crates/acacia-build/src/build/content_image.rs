use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_app::SettingsScope;
use acacia_fs::{walk_files, WalkOptions};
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
            path: image_path(relative)?,
            bytes: std::fs::read(path)?,
        });
    }
    Ok(())
}

fn image_path(path: &Path) -> Result<String, BuildError> {
    let path = Utf8Path::from_path(path).ok_or_else(|| {
        BuildError::Other(format!("content image entry path is not UTF-8: {path:?}"))
    })?;
    Ok(path.as_str().replace('\\', "/"))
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
    let mut temp_name = OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(".tmp-{}-{id}", std::process::id()));
    let temp_path = parent.join(temp_name);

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

    #[test]
    fn content_image_preserves_unicode_keys_and_encoded_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("遊戲 data");
        let out = temp.path().join("輸出 image");
        let setting = "settings/project/畫面 設定.acaciadata";
        let world = "worlds/第一 關.bin";
        let payload = b"\x00\xff\x80\r\n";
        write_fixture_file(&data_dir, "runtime.bin", payload);
        write_fixture_file(&data_dir, setting, payload);
        write_fixture_file(&data_dir, world, payload);

        write_content_image(&data_dir, &out).unwrap();
        let actual = std::fs::read(out).unwrap();
        let mut expected = ContentImageBuilder::new(payload.to_vec());
        expected.add_setting(setting, payload.as_slice()).unwrap();
        expected.add_node(world, payload.as_slice()).unwrap();
        assert_eq!(actual, expected.encode().unwrap());
        let image = ContentImage::from_bytes(&actual).unwrap();
        assert_eq!(image.setting(setting), Some(payload.as_slice()));
        assert_eq!(image.node(world), Some(payload.as_slice()));
    }

    #[test]
    fn image_keys_keep_the_established_backslash_convention() {
        assert_eq!(
            image_path(Path::new(r"worlds\第一 關.bin")).unwrap(),
            "worlds/第一 關.bin"
        );
        assert_eq!(
            image_path(Path::new("worlds/./第一 關.bin")).unwrap(),
            "worlds/./第一 關.bin"
        );
    }

    #[cfg(unix)]
    #[test]
    fn image_keys_reject_non_utf8() {
        use std::os::unix::ffi::OsStrExt;

        let path = Path::new(std::ffi::OsStr::from_bytes(b"worlds/bad-\xff.bin"));
        let error = image_path(path).unwrap_err();
        assert!(matches!(error, BuildError::Other(message) if message.contains("not UTF-8")));
    }

    // Apple filesystems reject these fixture names before collection can run.
    #[cfg(all(unix, not(target_vendor = "apple")))]
    #[test]
    fn content_image_rejects_non_utf8_keys_before_replacing_output() {
        use std::os::unix::ffi::OsStringExt;

        for (root, suffix) in [("worlds", ".bin"), ("settings/project", ".acaciadata")] {
            let temp = tempfile::tempdir().unwrap();
            let data_dir = temp.path().join("data");
            let out = temp.path().join("content.image");
            write_fixture_file(&data_dir, "runtime.bin", b"runtime");
            let root = data_dir.join(root);
            std::fs::create_dir_all(&root).unwrap();
            let mut name = OsString::from_vec(b"bad-\xff".to_vec());
            name.push(suffix);
            std::fs::write(root.join(name), b"payload").unwrap();
            std::fs::write(&out, b"previous image").unwrap();

            let error = write_content_image(&data_dir, &out).unwrap_err();
            assert!(matches!(error, BuildError::Other(message) if message.contains("not UTF-8")));
            assert_eq!(std::fs::read(out).unwrap(), b"previous image");
        }
    }

    #[cfg(all(unix, not(target_vendor = "apple")))]
    #[test]
    fn content_image_keeps_native_input_and_output_paths() {
        use std::os::unix::ffi::OsStringExt;

        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join(OsString::from_vec(b"data-\xff".to_vec()));
        // Lossy replacement would triple this name's length and exceed NAME_MAX.
        let out = temp.path().join(OsString::from_vec(vec![0xff; 100]));
        write_fixture_file(&data_dir, "runtime.bin", b"runtime");
        write_fixture_file(&data_dir, r"worlds/第一\關.bin", b"world");

        write_content_image(&data_dir, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let image = ContentImage::from_bytes(&bytes).unwrap();
        assert_eq!(image.node("worlds/第一/關.bin"), Some(b"world".as_slice()));
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn content_image_reads_literal_backslashes_before_converting_keys() {
        let temp = tempfile::tempdir().unwrap();
        let out = temp.path().join("content.image");
        write_fixture_file(temp.path(), "runtime.bin", b"runtime");
        write_fixture_file(temp.path(), r"worlds/第一\關.bin", b"world");

        write_content_image(temp.path(), &out).unwrap();
        let bytes = std::fs::read(out).unwrap();
        let image = ContentImage::from_bytes(&bytes).unwrap();
        assert_eq!(image.node("worlds/第一/關.bin"), Some(b"world".as_slice()));
    }
}
