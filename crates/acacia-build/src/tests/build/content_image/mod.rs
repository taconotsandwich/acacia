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
    write_fixture_file(&data_dir, "settings/project/nested/gameplay.acaciadata", b"gameplay");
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
    write_fixture_file(&data_dir, "settings/project/render.acaciadata", b"render-settings");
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
    assert_eq!(image.node("worlds/main.bin"), Some(b"main-world".as_slice()));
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
    assert!(matches!(
        &error,
        BuildError::Assets(asset)
            if matches!(asset.as_ref(), crate::error::AssetBuildError::NonUtf8ContentImageEntryPath { .. })
    ));
    assert!(error.to_string().contains("not UTF-8"));
}

// Apple filesystems reject these fixture names before collection can run.
#[cfg(all(unix, not(target_vendor = "apple")))]
#[test]
fn content_image_rejects_non_utf8_keys_before_replacing_output() {
    use std::ffi::OsString;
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
        assert!(matches!(
            &error,
            BuildError::Assets(asset)
                if matches!(asset.as_ref(), crate::error::AssetBuildError::NonUtf8ContentImageEntryPath { .. })
        ));
        assert!(error.to_string().contains("not UTF-8"));
        assert_eq!(std::fs::read(out).unwrap(), b"previous image");
    }
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[test]
fn content_image_keeps_native_input_and_output_paths() {
    use std::ffi::OsString;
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
