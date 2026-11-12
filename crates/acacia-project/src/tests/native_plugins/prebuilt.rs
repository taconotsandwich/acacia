use acacia_asset::hash_file;
use acacia_dylib::prebuilt_library::{PrebuiltLibraryError, prebuilt_library_file_name};

use super::*;

/// How the linker names the directory of the image being loaded.
#[cfg(target_os = "macos")]
const LOADER_DIR: &str = "@loader_path";
#[cfg(not(target_os = "macos"))]
const LOADER_DIR: &str = "$ORIGIN";

/// The public header's C plugin, whose entry is `c_plugin`'s, built for this
/// machine as the library `key` lists for it.
fn build_c_plugin(project: &Path, key: &str) -> String {
    build_c_plugin_with(project, key, &[])
}

fn build_c_plugin_with(project: &Path, key: &str, flags: &[&str]) -> String {
    let file_name = prebuilt_library_file_name(key, TARGET_TRIPLE).unwrap();
    let relative = format!("plugins/{key}/{file_name}");
    let library = project.join(&relative);
    std::fs::create_dir_all(library.parent().unwrap()).unwrap();
    let dylib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-dylib");
    let output = Command::new("cc")
        .args(["-shared", "-fPIC", "-fvisibility=hidden", "-I"])
        .arg(dylib.join("include"))
        .args(flags)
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

/// The project's `acacia.toml`, on disk for what reads it there.
fn write_library_project(project: &Path, entries: &str) -> ProjectManifest {
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"prebuilt\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{entries}\n"
        ),
    )
    .unwrap();
    ProjectManifest::load(project).unwrap()
}

fn host_artifacts(project: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(&project.canonicalize().unwrap()).join("native-host")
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

#[test]
fn a_built_importer_is_published_under_its_digest() {
    let project = tempfile::tempdir().unwrap();
    let library = build_c_plugin(project.path(), "c_plugin");
    let manifest = importer_manifest(&library_entry(
        "c_plugin",
        false,
        &[(TARGET_TRIPLE, &library)],
    ));

    let artifacts = prepare_host_importer_artifacts(
        project.path(),
        &manifest,
        HostPluginRole::Client,
        None,
        &|| false,
    )
    .unwrap();

    let digest = hash_file(&project.path().join(&library)).unwrap();
    let file_name = prebuilt_library_file_name("c_plugin", TARGET_TRIPLE).unwrap();
    assert_eq!(
        artifacts,
        [HostPluginArtifact {
            key: "c_plugin".to_owned(),
            package_name: "c_plugin".to_owned(),
            path: host_artifacts(project.path())
                .join("c_plugin/artifacts")
                .join(digest.as_str())
                .join(file_name),
            library_sha256: digest,
        }]
    );
    assert!(artifacts[0].path.is_file());
}

#[test]
fn a_built_editor_plugin_is_published_until_its_library_changes() {
    let project = tempfile::tempdir().unwrap();
    let library = build_c_plugin(project.path(), "c_plugin");
    let manifest = write_library_project(
        project.path(),
        &library_entry("c_plugin", true, &[(TARGET_TRIPLE, &library)]),
    );

    let image = editor_native::build(project.path(), &manifest, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(image.plugins.len(), 1);
    assert_eq!(image.plugins[0].key, "c_plugin");
    assert!(image.plugins[0].library.is_file());
    assert_eq!(
        image.plugins[0].library.file_name(),
        Path::new(&library).file_name()
    );
    assert_eq!(
        editor_native::EditorNativeImage::load(project.path()).unwrap(),
        Some(image.clone())
    );

    build_c_plugin_with(project.path(), "c_plugin", &["-O2"]);
    assert!(
        editor_native::EditorNativeImage::load(project.path())
            .unwrap_err()
            .contains("rebuild")
    );

    let rebuilt = editor_native::build(project.path(), &manifest, &|| false)
        .unwrap()
        .unwrap();
    assert_ne!(rebuilt.plugins[0].library, image.plugins[0].library);
    assert_eq!(
        editor_native::EditorNativeImage::load(project.path()).unwrap(),
        Some(rebuilt)
    );
}

#[test]
fn a_built_library_with_a_private_search_path_is_refused() {
    let project = tempfile::tempdir().unwrap();
    let rpath = format!("-Wl,-rpath,{LOADER_DIR}");
    let library = build_c_plugin_with(project.path(), "c_plugin", &[&rpath]);
    let manifest = importer_manifest(&library_entry(
        "c_plugin",
        true,
        &[(TARGET_TRIPLE, &library)],
    ));

    let error = editor_native::build(project.path(), &manifest, &|| false).unwrap_err();

    assert!(
        matches!(
            &error,
            NativePluginError::UnsupportedImporterDependencies { plugin, .. } if plugin == "c_plugin"
        ),
        "{error}"
    );
    assert!(error.to_string().contains(LOADER_DIR));
    assert!(
        !host_artifacts(project.path())
            .join("c_plugin/artifacts")
            .exists()
    );
}
