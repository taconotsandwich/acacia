use super::*;

#[cfg(unix)]
mod control;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod dependency_contract;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod prebuilt;

fn acacia_server(command: &Command) -> Option<Option<&std::ffi::OsStr>> {
    command
        .get_envs()
        .find(|(key, _)| *key == "ACACIA_SERVER")
        .map(|(_, value)| value)
}

#[test]
fn the_runtime_role_alone_decides_acacia_server() {
    for inherited in [None, Some("1")] {
        let mut server = Command::new("cargo");
        let mut client = Command::new("cargo");
        if let Some(value) = inherited {
            server.env("ACACIA_SERVER", value);
            client.env("ACACIA_SERVER", value);
        }
        apply_runtime_role(&mut server, RuntimeRole::Server);
        apply_runtime_role(&mut client, RuntimeRole::Client);
        assert_eq!(acacia_server(&server), Some(Some(std::ffi::OsStr::new("1"))));
        assert_eq!(acacia_server(&client), Some(None));
    }
}

#[test]
fn a_missing_library_file_is_an_error() {
    use acacia_dylib::prebuilt_library::{PrebuiltLibraryError, prebuilt_library_file_name};

    let project = tempfile::tempdir().unwrap();
    let file_name = prebuilt_library_file_name("c_plugin", TARGET_TRIPLE).unwrap();
    let manifest = importer_manifest(&format!(
        "c_plugin = {{ importers = true, library = {{ {TARGET_TRIPLE} = \"plugins/{file_name}\" }} }}"
    ));
    let error = prebuilt_native_plugins(project.path(), &manifest, TARGET_TRIPLE, |_| true).unwrap_err();

    let NativePluginError::InvalidPrebuiltLibrary { source, .. } = &error else {
        panic!("{error}")
    };
    assert!(matches!(source.as_ref(), PrebuiltLibraryError::IO { .. }));
    assert_eq!(
        std::error::Error::source(&error).unwrap().to_string(),
        source.to_string()
    );
    assert!(std::mem::size_of::<NativePluginError>() < 128);
}

fn write_importer_plugin(project_dir: &Path, key: &str, package_name: &str) {
    write_importer_plugin_with_options(project_dir, key, package_name, None, false);
}

fn write_importer_plugin_with_options(
    project_dir: &Path,
    key: &str,
    package_name: &str,
    library_name: Option<&str>,
    server_variant: bool,
) {
    let crate_dir = project_dir.join("plugins").join(key);
    std::fs::create_dir_all(crate_dir.join("src")).unwrap();
    let library_name = library_name
        .map(|name| format!("name = \"{name}\"\n"))
        .unwrap_or_default();
    let features = if server_variant {
        "\n[features]\nserver = []\n"
    } else {
        ""
    };
    std::fs::write(
        crate_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\n{library_name}crate-type = [\"cdylib\"]\n{features}\n"
        ),
    )
    .unwrap();
    crate::cargo_workspace::write_default(project_dir, &["plugins/*"]).unwrap();
    let source = if server_variant {
        "#[cfg(feature = \"server\")]\n#[unsafe(no_mangle)]\npub extern \"C\" fn importer_probe() -> u32 { 11 }\n\n#[cfg(not(feature = \"server\"))]\n#[unsafe(no_mangle)]\npub extern \"C\" fn importer_probe() -> u32 { 7 }\n"
    } else {
        "#[unsafe(no_mangle)]\npub extern \"C\" fn importer_probe() -> u32 { 7 }\n"
    };
    std::fs::write(crate_dir.join("src/lib.rs"), source).unwrap();
}

fn importer_manifest(entries: &str) -> ProjectManifest {
    ProjectManifest::from_toml(&format!(
        "[project]\nname = \"native-importer-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{entries}\n"
    ))
    .unwrap()
}

#[test]
fn resolves_plugins_in_manifest_key_order() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "zeta", "zeta-plugin");
    write_importer_plugin(project.path(), "alpha", "alpha-plugin");
    let manifest = importer_manifest(
        "zeta = { path = \"plugins/zeta\", importers = true }\nalpha = { path = \"plugins/alpha\", importers = true }",
    );

    let resolved = resolve_native_plugins(project.path(), &manifest, None, &|| false).unwrap();

    assert_eq!(resolved[0].declared.key, "alpha");
    assert_eq!(resolved[0].declared.package_name, "alpha-plugin");
    assert_eq!(resolved[0].declared.library_name, "alpha_plugin");
    assert!(resolved[0].declared.crate_dir.is_absolute());
    assert_eq!(resolved[1].declared.key, "zeta");
}

#[test]
fn reserved_engine_import_keys_fail_before_plugin_path_access() {
    let project = tempfile::tempdir().unwrap();
    for key in ["acacia_ffi", "acacia_net", "acacia_http_server"] {
        let manifest = importer_manifest(&format!(
            "{key} = {{ path = \"plugins/not-present\", importers = false }}"
        ));

        let error = resolve_native_plugins_for_target(
            project.path(),
            &manifest,
            "x86_64-unknown-linux-gnu",
            RuntimeRole::Client,
            None,
            &|| false,
        )
        .unwrap_err();

        assert!(
            matches!(&error, NativePluginError::ReservedImportName { key: rejected } if rejected == key),
            "reserved identity must be rejected before resolving its missing path: {error}"
        );
        assert!(error.to_string().contains("choose a different project key"));
        assert!(!project.path().join("plugins").exists());
    }
}

#[test]
fn builds_declared_importer_for_the_rust_host() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-importer");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = true }");

    let artifacts =
        prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false).unwrap();

    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0].key, "sample");
    assert_eq!(artifacts[0].package_name, "sample-importer");
    assert_eq!(
        artifacts[0].path.file_name().unwrap(),
        std::ffi::OsStr::new(&acacia_dylib::dylib_filename("sample_importer"))
    );
    assert!(artifacts[0].path.is_file());
    assert!(artifacts[0].path.is_absolute());
    assert_eq!(
        artifacts[0].library_sha256,
        acacia_asset::hash_file(&artifacts[0].path).unwrap()
    );
    assert_eq!(
        artifacts[0].path.parent().unwrap().file_name().unwrap(),
        std::ffi::OsStr::new(artifacts[0].library_sha256.as_str())
    );
}

#[test]
fn host_importer_build_ignores_runtime_only_plugin_crates() {
    let project = tempfile::tempdir().unwrap();
    let manifest = importer_manifest("runtime = { path = \"plugins/not-present\", importers = false }");

    let artifacts =
        prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false).unwrap();

    assert!(artifacts.is_empty());
}

#[test]
fn host_importer_build_requires_a_current_cdylib_output() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-importer");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = true }");
    let first =
        prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false).unwrap();
    assert!(first[0].path.is_file());

    let cargo_manifest = project.path().join("plugins/sample/Cargo.toml");
    let manifest_without_cdylib = std::fs::read_to_string(&cargo_manifest)
        .unwrap()
        .replace("crate-type = [\"cdylib\"]", "crate-type = [\"rlib\"]");
    std::fs::write(&cargo_manifest, manifest_without_cdylib).unwrap();

    let error =
        prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false).unwrap_err();
    assert!(matches!(error, NativePluginError::MissingImporterCdylib { .. }));
}

#[test]
fn host_importer_build_rejects_a_tampered_snapshot() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-importer");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = true }");
    let artifact = prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false)
        .unwrap()
        .remove(0);
    std::fs::write(&artifact.path, b"tampered native importer").unwrap();

    let error =
        prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false).unwrap_err();

    assert!(matches!(
        error,
        NativePluginError::SnapshotDigestMismatch {
            expected,
            ..
        } if expected == artifact.library_sha256
    ));
}

#[test]
fn relative_project_path_and_explicit_library_name_resolve_the_host_artifact() {
    let current_dir = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
    let fixtures = current_dir.join("target");
    std::fs::create_dir_all(&fixtures).unwrap();
    let project = tempfile::Builder::new()
        .prefix("acacia-relative-native-plugin-")
        .tempdir_in(&fixtures)
        .unwrap();
    write_importer_plugin_with_options(
        project.path(),
        "sample",
        "sample-package",
        Some("custom_importer"),
        false,
    );
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = true }");
    let relative_project = project.path().strip_prefix(&current_dir).unwrap();

    // Keep git status read-only so it never rewrites the worktree index that
    // acacia-engine-identity's build script watches.
    let status = Command::new("git")
        .current_dir(&current_dir)
        .args(["status", "--porcelain=v1", "--untracked-files=no", "--"])
        .arg(relative_project)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .unwrap();
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    assert!(
        status.stdout.is_empty(),
        "relative fixture changes the engine's Git identity: {}",
        String::from_utf8_lossy(&status.stdout)
    );

    let resolved = resolve_native_plugins(relative_project, &manifest, None, &|| false).unwrap();
    assert_eq!(resolved[0].declared.package_name, "sample-package");
    assert_eq!(resolved[0].declared.library_name, "custom_importer");
    assert!(resolved[0].declared.crate_dir.is_absolute());

    let artifacts =
        prepare_host_importer_artifacts(relative_project, &manifest, RuntimeRole::Client, None, &|| false).unwrap();
    let expected_filename = acacia_dylib::dylib_filename("custom_importer");
    assert_eq!(
        artifacts[0].path.file_name().unwrap(),
        std::ffi::OsStr::new(&expected_filename)
    );
    assert!(artifacts[0].path.is_absolute());
    assert!(artifacts[0].path.is_file());
}

#[test]
fn runtime_plugin_build_without_declared_plugins_touches_nothing() {
    let project = tempfile::tempdir().unwrap();
    let manifest = importer_manifest("");

    let artifacts = build_runtime_plugins(project.path(), &manifest, RuntimeRole::Client, &|| false).unwrap();

    assert!(artifacts.is_empty());
    assert!(
        !acacia_paths::project_cache_dir(project.path()).exists(),
        "a project without native plugins must not gain a build cache"
    );
}

#[test]
fn runtime_plugin_build_writes_the_dylib_play_mode_loads() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-runtime");
    // Runtime-only: play loads it, so the build must cover it even though the
    // importer host would skip it.
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = false }");

    let artifacts = build_runtime_plugins(project.path(), &manifest, RuntimeRole::Client, &|| false).unwrap();

    assert_eq!(artifacts.len(), 1);
    let plugins = resolve_native_plugins(project.path(), &manifest, None, &|| false).unwrap();
    assert_eq!(artifacts[0], plugins[0].dylib_path());
    assert!(artifacts[0].is_file());
}

/// Each role's process loads the library built for it: with the crate's
/// `server` feature only for the server, and in a place of its own, so a
/// build for one role leaves the library of the other as it was.
#[test]
fn a_plugin_library_is_built_for_the_role_that_loads_it() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin_with_options(project.path(), "sample", "sample-runtime", None, true);
    std::fs::write(
        project.path().join("plugins/sample/src/lib.rs"),
        "#[cfg(feature = \"server\")]\n#[unsafe(no_mangle)]\npub extern \"C\" fn loaded_by_the_server() {}\n\n\
         #[cfg(not(feature = \"server\"))]\n#[unsafe(no_mangle)]\npub extern \"C\" fn loaded_by_the_client() {}\n",
    )
    .unwrap();
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = false }");
    let target = rustc_host_target(None, &|| false).unwrap();
    let build = |role: RuntimeRole| {
        let plugins =
            resolve_native_plugins_for_target(project.path(), &manifest, &target, role, None, &|| false).unwrap();
        assert_eq!(plugins[0].role, role);
        let path = build_plugin_library(project.path(), &plugins[0], None, &|| false).unwrap();
        assert_eq!(path, plugins[0].dylib_path());
        path
    };
    let exports = |library: &[u8], symbol: &str| library.windows(symbol.len()).any(|name| name == symbol.as_bytes());

    let client_path = build(RuntimeRole::Client);
    let client = std::fs::read(&client_path).unwrap();
    let server_path = build(RuntimeRole::Server);
    let server = std::fs::read(&server_path).unwrap();

    assert_ne!(client_path, server_path);
    assert_eq!(std::fs::read(&client_path).unwrap(), client);
    assert!(exports(&client, "loaded_by_the_client") && !exports(&client, "loaded_by_the_server"));
    assert!(exports(&server, "loaded_by_the_server") && !exports(&server, "loaded_by_the_client"));
}

#[test]
fn a_plugin_library_build_stops_at_its_deadline() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-runtime");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = false }");
    let plugins = resolve_native_plugins(project.path(), &manifest, None, &|| false).unwrap();

    let error =
        build_plugin_library(project.path(), &plugins[0], Some(std::time::Instant::now()), &|| false).unwrap_err();

    let NativePluginError::Process(error) = error else {
        panic!("a deadline must stay a process error: {error}");
    };
    assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
    assert!(!plugins[0].dylib_path().exists());
}

#[test]
fn runtime_plugin_build_reports_cancellation() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-runtime");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = false }");

    let error = build_runtime_plugins(project.path(), &manifest, RuntimeRole::Client, &|| true).unwrap_err();

    assert!(
        matches!(&error, NativePluginError::BuildCancelled { .. }),
        "cancellation during resolution must retain the build cancellation result: {error}"
    );
    assert!(!acacia_paths::project_cache_dir(project.path()).exists());
}

#[test]
fn client_and_server_builds_keep_distinct_immutable_snapshots() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin_with_options(project.path(), "sample", "sample-importer", None, true);
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = true }");

    let client = prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Client, None, &|| false)
        .unwrap()
        .remove(0);
    let client_bytes = std::fs::read(&client.path).unwrap();
    let server = prepare_host_importer_artifacts(project.path(), &manifest, RuntimeRole::Server, None, &|| false)
        .unwrap()
        .remove(0);

    assert_ne!(client.path, server.path);
    assert_ne!(client.library_sha256, server.library_sha256);
    assert_eq!(std::fs::read(&client.path).unwrap(), client_bytes);
    assert_ne!(std::fs::read(&server.path).unwrap(), client_bytes);
    assert!(client.path.is_file());
    assert!(server.path.is_file());
}

#[test]
fn a_crate_names_the_script_api_only_through_its_own_dependencies() {
    let project = tempfile::tempdir().unwrap();
    let write = |name: &str, dependencies: &str| {
        let dir = project.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{dependencies}"),
        )
        .unwrap();
    };
    write("direct", "[dependencies]\nacacia-script-rs = { path = \"../x\" }\n");
    write(
        "facade",
        "[dependencies]\nacacia = { path = \"../x\", features = [\"script\"] }\n",
    );
    write(
        "facade_feature",
        "[dependencies]\ngame-api = { package = \"acacia\", path = \"../x\", optional = true }\n\
         [features]\nscripts = [\"game-api?/script\"]\n",
    );
    write(
        "facade_without_script",
        "[dependencies]\nacacia = { path = \"../x\", features = [\"std\"] }\n",
    );
    std::fs::write(
        project.path().join("Cargo.toml"),
        "[workspace]\nmembers = []\n[workspace.dependencies]\n\
         acacia = { path = \"x\", features = [\"script\"] }\n\
         plain-acacia = { package = \"acacia\", path = \"x\" }\n",
    )
    .unwrap();
    write("facade_inherited", "[dependencies]\nacacia = { workspace = true }\n");
    write(
        "facade_inherited_plain",
        "[dependencies]\nplain-acacia = { workspace = true }\n",
    );
    write(
        "facade_inherited_plain_script",
        "[dependencies]\nplain-acacia = { workspace = true, features = [\"script\"] }\n",
    );
    write("inherited_undeclared", "[dependencies]\nother = { workspace = true }\n");
    write(
        "renamed",
        "[dependencies]\nscripts = { package = \"acacia-script-rs\", path = \"../x\" }\n",
    );
    write(
        "per_target",
        "[target.'cfg(unix)'.dependencies]\nacacia-script-rs = { path = \"../x\" }\n",
    );
    write(
        "native_only",
        "[dependencies]\nacacia-dylib = { path = \"../x\" }\n[dev-dependencies]\nacacia-script-rs = { path = \"../x\" }\n",
    );

    for scripted in [
        "direct",
        "facade",
        "facade_feature",
        "facade_inherited",
        "facade_inherited_plain_script",
        "renamed",
        "per_target",
    ] {
        assert_eq!(
            crate_names_script_api(project.path(), scripted),
            Some(true),
            "{scripted}"
        );
    }
    assert_eq!(crate_names_script_api(project.path(), "native_only"), Some(false));
    assert_eq!(
        crate_names_script_api(project.path(), "facade_without_script"),
        Some(false)
    );
    assert_eq!(
        crate_names_script_api(project.path(), "facade_inherited_plain"),
        Some(false)
    );
    assert_eq!(crate_names_script_api(project.path(), "inherited_undeclared"), None);
    assert_eq!(crate_names_script_api(project.path(), "missing"), None);
}
