use acacia_dylib::prebuilt_library::{PrebuiltLibraryError, prebuilt_library_file_name};

use super::*;

/// The public header's C plugin, whose entry is `c_plugin`'s, built for this
/// machine as the library `key` lists for it.
pub(super) fn build_c_plugin(project: &Path, key: &str) -> String {
    let file_name = prebuilt_library_file_name(key, TARGET_TRIPLE).unwrap();
    let relative = format!("plugins/{key}/{file_name}");
    let library = project.join(&relative);
    std::fs::create_dir_all(library.parent().unwrap()).unwrap();
    let dylib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-dylib");
    let output = Command::new("cc")
        .args(["-shared", "-fPIC", "-fvisibility=hidden", "-I"])
        .arg(dylib.join("include"))
        .arg(dylib.join("tests/fixtures/c-plugin/c_plugin.c"))
        .arg("-o")
        .arg(&library)
        .output()
        .expect("prebuilt plugin tests require cc");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    relative
}

fn library_entry(key: &str, editor: bool, libraries: &[(&str, &str)]) -> String {
    let libraries = libraries
        .iter()
        .map(|(target, path)| format!("{target} = \"{path}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{key} = {{ importers = true, editor = {editor}, library = {{ {libraries} }} }}")
}

#[test]
fn a_built_library_resolves_for_its_target() {
    let project = tempfile::tempdir().unwrap();
    let library = build_c_plugin(project.path(), "c_plugin");
    let manifest = importer_manifest(&library_entry(
        "c_plugin",
        true,
        &[
            (TARGET_TRIPLE, &library),
            ("x86_64-pc-windows-msvc", "plugins/c_plugin/c_plugin.dll"),
        ],
    ));

    let plugins =
        prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |_| true).unwrap();

    assert_eq!(
        plugins,
        [PrebuiltNativePlugin {
            key: "c_plugin".to_owned(),
            path: project.path().canonicalize().unwrap().join(&library),
            importers: true,
            editor: true,
        }]
    );
    // The crate build has nothing to do, and asks rustc nothing.
    assert!(
        resolve_native_plugins(project.path(), &manifest, None, &|| false)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn selection_and_crate_entries_leave_libraries_out() {
    let project = tempfile::tempdir().unwrap();
    let library = build_c_plugin(project.path(), "c_plugin");
    let manifest = importer_manifest(&format!(
        "{}\nnoise = {{ path = \"plugins/noise\", importers = true, editor = true }}",
        library_entry("c_plugin", false, &[(TARGET_TRIPLE, &library)])
    ));

    let editor = prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |plugin| {
        plugin.editor
    })
    .unwrap();
    assert!(editor.is_empty());
    let all = prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |_| true).unwrap();
    assert_eq!(
        all.iter().map(|plugin| &plugin.key).collect::<Vec<_>>(),
        ["c_plugin"]
    );
}

#[test]
fn a_target_without_a_library_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    let manifest = importer_manifest(&library_entry(
        "c_plugin",
        false,
        &[("x86_64-pc-windows-msvc", "plugins/c_plugin/c_plugin.dll")],
    ));

    let error =
        prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |_| true).unwrap_err();

    assert!(
        matches!(
            &error,
            NativePluginError::MissingPrebuiltLibrary { plugin, target }
                if plugin == "c_plugin" && target == TARGET_TRIPLE
        ),
        "{error}"
    );
}

#[test]
fn a_missing_library_file_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    let file_name = prebuilt_library_file_name("c_plugin", TARGET_TRIPLE).unwrap();
    let manifest = importer_manifest(&library_entry(
        "c_plugin",
        false,
        &[(TARGET_TRIPLE, &format!("plugins/{file_name}"))],
    ));

    let error =
        prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |_| true).unwrap_err();

    assert!(
        matches!(
            &error,
            NativePluginError::InvalidPrebuiltLibrary {
                source: PrebuiltLibraryError::Io { .. },
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_library_without_its_entry_is_refused() {
    let project = tempfile::tempdir().unwrap();
    let built = build_c_plugin(project.path(), "c_plugin");
    let renamed = format!(
        "plugins/{}",
        prebuilt_library_file_name("other", TARGET_TRIPLE).unwrap()
    );
    std::fs::copy(project.path().join(built), project.path().join(&renamed)).unwrap();
    let manifest = importer_manifest(&library_entry("other", false, &[(TARGET_TRIPLE, &renamed)]));

    let error =
        prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |_| true).unwrap_err();

    assert!(
        matches!(
            &error,
            NativePluginError::InvalidPrebuiltLibrary {
                plugin,
                source: PrebuiltLibraryError::MissingEntry { entry, .. },
            } if plugin == "other" && entry == "acacia_plugin_entry_other"
        ),
        "{error}"
    );
}
