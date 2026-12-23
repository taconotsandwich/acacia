use std::time::Duration;

use super::*;
use acacia_project::native_plugins::resolve_native_plugins;

const PLUGIN_KEY: &str = "sample";
const PACKAGE_NAME: &str = "sample-plugin";
const LIBRARY_NAME: &str = "sample_plugin";

fn write_at(path: &Path, contents: &str, modified: SystemTime) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent directory");
    }
    std::fs::write(path, contents).expect("write fixture file");
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("reopen fixture file")
        .set_modified(modified)
        .expect("stamp fixture modification time");
}

fn plugin_dir(project: &Path) -> PathBuf {
    project.join("plugins").join(PLUGIN_KEY)
}

/// A project manifest declaring the fixture plugin crate, plus the crate's own
/// `Cargo.toml` - resolution parses it, so it has to be real TOML naming a
/// package and a library.
fn write_plugin_project(project: &Path, manifest_modified: SystemTime) {
    write_at(
        &project.join("acacia.toml"),
        &format!(
            "[project]\nname = \"native-plugin-freshness\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{PLUGIN_KEY} = {{ path = \"plugins/{PLUGIN_KEY}\", importers = false }}\n"
        ),
        manifest_modified,
    );
    write_at(
        &plugin_dir(project).join("Cargo.toml"),
        &format!(
            "[package]\nname = \"{PACKAGE_NAME}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\nname = \"{LIBRARY_NAME}\"\ncrate-type = [\"cdylib\"]\n\n"
        ),
        manifest_modified,
    );
    write_plugin_source(project, "src/lib.rs", manifest_modified);
    acacia_project::cargo_workspace::write_default(project, &["plugins/*"]).unwrap();
    let workspace = project.join("Cargo.toml");
    write_at(
        &workspace,
        &std::fs::read_to_string(&workspace).unwrap(),
        manifest_modified,
    );
    // Match a real prior build: Cargo has already written its canonical lockfile
    // before the fixture assigns the source and artifact timestamps.
    let output = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["generate-lockfile", "--offline"])
        .current_dir(plugin_dir(project))
        .output()
        .expect("generate fixture lockfile");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let lockfile = project.join("Cargo.lock");
    write_at(
        &lockfile,
        &std::fs::read_to_string(&lockfile).expect("read generated lockfile"),
        manifest_modified,
    );
}

fn write_plugin_source(project: &Path, relative: &str, modified: SystemTime) {
    write_at(&plugin_dir(project).join(relative), "", modified);
}

fn write_plugin_artifact(project: &Path, modified: SystemTime) {
    write_role_plugin_artifact(project, RuntimeRole::Client, modified);
}

fn write_role_plugin_artifact(project: &Path, role: RuntimeRole, modified: SystemTime) {
    let manifest = ProjectManifest::load(project).expect("load fixture manifest");
    let plugins = resolve_native_plugins_for_target(project, &manifest, TARGET_TRIPLE, role, None, &|| false)
        .expect("resolve fixture plugin");
    write_at(&plugins[0].dylib_path(), "", modified);
}

/// Publish a Play image of `role` whose files are stamped at `modified`, and
/// return it with its receipt.
fn publish_image(project: &Path, role: RuntimeRole, modified: SystemTime) -> (ProjectPlayImage, String) {
    let root = role_image_root(project, role);
    let executable = root.join("images/fixture/project-play");
    let metadata = root.join("images/fixture/scripts.json");
    let editor_declarations = root.join("images/fixture/editor-declarations.json");
    write_at(&executable, "fixture", modified);
    write_at(&metadata, "{}", modified);
    write_at(&editor_declarations, "{}", modified);
    let manifest = ProjectManifest::load(project).unwrap();
    let plugins = resolve_native_plugins_for_target(project, &manifest, TARGET_TRIPLE, role, None, &|| false).unwrap();
    let image = ProjectPlayImage {
        engine_source: acacia_project::native_plugins::EngineSource {
            root: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap(),
            identity: acacia_engine_identity::compiled(),
        },
        executable,
        manifest: metadata,
        editor_declarations,
        project_root: project.to_path_buf(),
        script_crates: plugins
            .into_iter()
            .filter(|plugin| plugin.links_script_api)
            .map(|plugin| plugin.declared.crate_dir)
            .collect(),
    };
    let fingerprint = match role {
        RuntimeRole::Client => ProjectPlayImage::fingerprint(&manifest),
        RuntimeRole::Server => ProjectPlayImage::server_fingerprint(&manifest),
    };
    let mut receipt = serde_json::to_value(&image).unwrap();
    receipt["input_fingerprint"] = serde_json::to_value(fingerprint.unwrap()).unwrap();
    let receipt = serde_json::to_string(&receipt).unwrap();
    write_at(&root.join("current.json"), &receipt, modified);
    (image, receipt)
}

fn epoch(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

#[test]
fn rust_script_freshness_uses_the_published_project_image() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    write_plugin_project(&project, epoch(10));
    let manifest = plugin_dir(&project).join("Cargo.toml");
    let contents = std::fs::read_to_string(&manifest)
        .unwrap()
        .replace("[\"cdylib\"]", "[\"rlib\"]");
    write_at(
        &manifest,
        &format!("{contents}\n[dependencies]\nacacia = {{ path = \"../../script-api\", features = [\"script\"] }}\n"),
        epoch(10),
    );
    write_at(
        &project.join("script-api/Cargo.toml"),
        "[package]\nname = \"acacia\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [dependencies]\nacacia-script-rs = { path = \"script-rs\", optional = true }\n\
         [features]\nscript = [\"dep:acacia-script-rs\"]\n",
        epoch(10),
    );
    write_at(&project.join("script-api/src/lib.rs"), "", epoch(10));
    write_at(
        &project.join("script-api/script-rs/Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        epoch(10),
    );
    write_at(&project.join("script-api/script-rs/src/lib.rs"), "", epoch(10));
    write_plugin_source(&project, "src/lib.rs", epoch(10));
    assert!(matches!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::NeverBuilt { .. }
    ));
    std::fs::File::options()
        .write(true)
        .open(project.join("Cargo.lock"))
        .unwrap()
        .set_modified(epoch(10))
        .unwrap();
    let (image, receipt) = publish_image(&project, RuntimeRole::Client, epoch(20));
    assert_eq!(image.script_crates, [plugin_dir(&project)]);
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );
    write_plugin_source(&project, "src/lib.rs", epoch(30));
    assert!(matches!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Stale { .. }
    ));
    write_at(
        &role_image_root(&project, RuntimeRole::Client).join("current.json"),
        &receipt,
        epoch(40),
    );
    assert_eq!(modified_time(&image.executable), Some(epoch(20)));
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );
}

#[test]
fn workspace_manifest_changes_invalidate_the_plugin_artifact() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    write_plugin_project(&project, epoch(10));
    let manifest = plugin_dir(&project).join("Cargo.toml");
    let contents = std::fs::read_to_string(&manifest).unwrap().replace("[workspace]", "");
    write_at(&manifest, &contents, epoch(10));
    let workspace_manifest = project.join("Cargo.toml");
    write_at(
        &workspace_manifest,
        "[workspace]\nmembers = [\"plugins/sample\"]\nresolver = \"2\"\n",
        epoch(10),
    );
    resolve_native_plugins(&project, &ProjectManifest::load(&project).unwrap(), None, &|| false).unwrap();
    std::fs::File::options()
        .write(true)
        .open(project.join("Cargo.lock"))
        .unwrap()
        .set_modified(epoch(10))
        .unwrap();
    write_plugin_artifact(&project, epoch(30));
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );
    std::fs::File::options()
        .write(true)
        .open(&workspace_manifest)
        .unwrap()
        .set_modified(epoch(40))
        .unwrap();
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Stale {
            plugin: PACKAGE_NAME.to_owned(),
            newest_source: workspace_manifest
        }
    );
}

#[test]
fn a_plugin_in_the_editor_also_waits_for_its_editor_build() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    write_plugin_project(&project, epoch(10));
    let declaration = project.join("acacia.toml");
    let contents = std::fs::read_to_string(&declaration)
        .unwrap()
        .replace("importers = false", "importers = false, editor = true");
    write_at(&declaration, &contents, epoch(10));
    write_plugin_artifact(&project, epoch(20));
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::NeverBuilt {
            plugin: PACKAGE_NAME.to_owned()
        }
    );

    let manifest = ProjectManifest::load(&project).unwrap();
    editor_native::build(&project, &manifest, &|| false).unwrap();
    let pointer = editor_native::pointer(&project);
    let published = std::fs::read_to_string(&pointer).unwrap();
    write_at(&pointer, &published, epoch(20));
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );

    // Only the editor's build fell behind the source, in any language the
    // plugin's `build.rs` compiles.
    for (source, built) in [
        ("native/glue.c", 30),
        ("native/glue.m", 40),
        ("native/glue.mm", 50),
        ("native/bridge.swift", 60),
    ] {
        write_plugin_source(&project, source, epoch(built - 5));
        write_plugin_artifact(&project, epoch(built));
        assert!(
            matches!(
                native_plugin_build_state(&project, RuntimeRole::Client),
                NativePluginBuildState::Stale { .. }
            ),
            "{source}"
        );
        write_at(&pointer, &published, epoch(built));
        assert_eq!(
            native_plugin_build_state(&project, RuntimeRole::Client),
            NativePluginBuildState::Fresh
        );
    }

    // Built with other features than the manifest now selects.
    let contents = contents.replace("editor = true", "editor = true, default-features = false");
    write_at(&declaration, &contents, epoch(10));
    assert!(matches!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::InvalidImage { .. }
    ));
}

#[test]
fn a_project_without_native_plugins_never_needs_a_rebuild() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    // No manifest at all.
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::NoPlugins
    );

    // A manifest with an empty `[native_plugins]` table is the ordinary case
    // for a project that never adopted Rust scripting.
    write_at(
        &project.join("acacia.toml"),
        "[project]\nname = \"no-plugins\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
        epoch(10),
    );
    let state = native_plugin_build_state(project, RuntimeRole::Client);
    assert_eq!(state, NativePluginBuildState::NoPlugins);
    assert!(!state.needs_rebuild());
}

#[test]
fn a_declared_plugin_whose_path_does_not_resolve_reports_no_plugins() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_at(
        &project.join("acacia.toml"),
        "[project]\nname = \"missing-plugin\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
        epoch(10),
    );

    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::NoPlugins
    );
}

#[test]
fn a_plugin_without_a_compiled_library_reports_never_built() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_plugin_project(project, epoch(10));
    write_plugin_source(project, "src/lib.rs", epoch(10));

    let state = native_plugin_build_state(project, RuntimeRole::Client);
    assert_eq!(
        state,
        NativePluginBuildState::NeverBuilt {
            plugin: PACKAGE_NAME.to_string(),
        }
    );
    assert!(state.needs_rebuild());
}

#[test]
fn a_source_newer_than_the_compiled_library_is_stale() {
    let temp = tempfile::tempdir().expect("create project root");
    // The resolver reports canonical paths, and macOS tempdirs sit behind
    // the `/var` -> `/private/var` symlink.
    let project = temp.path().canonicalize().expect("canonicalize root");
    let project = project.as_path();
    write_plugin_project(project, epoch(10));
    write_plugin_source(project, "src/lib.rs", epoch(20));
    write_plugin_artifact(project, epoch(30));
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );

    // A source edited after the build wins, and is the one reported.
    write_plugin_source(project, "src/systems/spin.rs", epoch(40));
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Stale {
            plugin: PACKAGE_NAME.to_string(),
            newest_source: plugin_dir(project).join("src/systems/spin.rs"),
        }
    );

    // The crate manifest counts as a source: editing it alone goes stale.
    write_plugin_artifact(project, epoch(50));
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );
    write_at(
        &plugin_dir(project).join("Cargo.toml"),
        &std::fs::read_to_string(plugin_dir(project).join("Cargo.toml")).expect("read plugin manifest"),
        epoch(60),
    );
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Stale {
            plugin: PACKAGE_NAME.to_string(),
            newest_source: plugin_dir(project).join("Cargo.toml"),
        }
    );

    // So does the lockfile: a different resolved graph is a different build.
    write_plugin_artifact(project, epoch(70));
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );
    let lockfile = project.join("Cargo.lock");
    write_at(
        &lockfile,
        &std::fs::read_to_string(&lockfile).expect("read resolved lockfile"),
        epoch(80),
    );
    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Stale {
            plugin: PACKAGE_NAME.to_string(),
            newest_source: project.join("Cargo.lock"),
        }
    );
}

#[test]
fn cargo_build_products_do_not_count_as_sources() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_plugin_project(project, epoch(10));
    write_plugin_source(project, "src/lib.rs", epoch(10));
    write_plugin_artifact(project, epoch(20));
    write_plugin_source(project, "target/debug/build/probe/out/generated.rs", epoch(30));
    write_plugin_source(project, "target/.rustc_info.toml", epoch(30));

    assert_eq!(
        native_plugin_build_state(project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );
}

#[test]
fn a_library_built_at_the_same_instant_as_its_sources_is_fresh() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_plugin_project(project, epoch(10));
    write_plugin_source(project, "src/lib.rs", epoch(10));
    write_plugin_artifact(project, epoch(10));

    let state = native_plugin_build_state(project, RuntimeRole::Client);
    assert_eq!(state, NativePluginBuildState::Fresh);
    assert!(!state.needs_rebuild());
}

/// The public header's C plugin, built for this machine as the library `key`
/// lists, under `plugins/`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn build_c_library(project: &Path, key: &str, flags: &[&str]) -> String {
    let relative = format!("plugins/{}", acacia_dylib::dylib_filename(key));
    let library = project.join(&relative);
    std::fs::create_dir_all(library.parent().unwrap()).unwrap();
    let dylib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-dylib");
    let output = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-fvisibility=hidden", "-I"])
        .arg(dylib.join("include"))
        .args(flags)
        .arg(dylib.join("tests/fixtures/c-plugin/c_plugin.c"))
        .arg("-o")
        .arg(&library)
        .output()
        .expect("prebuilt plugin tests require cc");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    relative
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_built_library_in_the_editor_waits_only_for_its_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    let library = build_c_library(&project, "c_plugin", &[]);
    let declare = |entry: &str| {
        std::fs::write(
            project.join("acacia.toml"),
            format!(
                "[project]\nname = \"native-plugin-freshness\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{entry}\n"
            ),
        )
        .unwrap();
        ProjectManifest::load(&project).unwrap()
    };
    let manifest = declare(&format!(
        "c_plugin = {{ importers = false, editor = true, library = {{ {TARGET_TRIPLE} = \"{library}\" }} }}"
    ));
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::NeverBuilt {
            plugin: "c_plugin".to_owned()
        }
    );

    editor_native::build(&project, &manifest, &|| false).unwrap();
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::Fresh
    );

    // Replaced by another build of the library, whatever its timestamp.
    build_c_library(&project, "c_plugin", &["-O2"]);
    assert!(
        matches!(
            native_plugin_build_state(&project, RuntimeRole::Client),
            NativePluginBuildState::InvalidImage { plugin, reason }
                if plugin == "c_plugin" && reason.contains("rebuild")
        ),
        "{:?}",
        native_plugin_build_state(&project, RuntimeRole::Client)
    );

    // A map without this machine's target says so, not that all is well.
    declare(
        "c_plugin = { importers = false, editor = true, library = { x86_64-pc-windows-msvc = \"plugins/c_plugin.dll\" } }",
    );
    assert!(
        matches!(
            native_plugin_build_state(&project, RuntimeRole::Client),
            NativePluginBuildState::InvalidImage { plugin, reason }
                if plugin == "c_plugin" && reason.contains(TARGET_TRIPLE)
        ),
        "{:?}",
        native_plugin_build_state(&project, RuntimeRole::Client)
    );

    // A library the editor does not load has nothing to build.
    declare(&format!(
        "c_plugin = {{ importers = false, library = {{ {TARGET_TRIPLE} = \"{library}\" }} }}"
    ));
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Client),
        NativePluginBuildState::NoPlugins
    );
}

/// The prebuilt child is a client, so a server without a Rust plugin still
/// needs an image, and an image of the client is none for the server.
#[test]
fn a_server_needs_its_own_image_in_every_project() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    let states = || [RuntimeRole::Client, RuntimeRole::Server].map(|role| native_plugin_build_state(&project, role));
    write_at(
        &project.join("acacia.toml"),
        "[project]\nname = \"no-plugins\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n\
         [build.features]\nparallel = false\n",
        epoch(10),
    );
    let never_built = NativePluginBuildState::NeverBuilt {
        plugin: "project-play".to_owned(),
    };
    assert_eq!(states(), [never_built.clone(), never_built.clone()]);

    publish_image(&project, RuntimeRole::Client, epoch(20));
    assert_eq!(states(), [NativePluginBuildState::Fresh, never_built]);
    publish_image(&project, RuntimeRole::Server, epoch(20));
    assert_eq!(states(), [NativePluginBuildState::Fresh, NativePluginBuildState::Fresh]);

    write_at(
        &project.join("acacia.toml"),
        "[project]\nname = \"no-plugins\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
        epoch(10),
    );
    let [client, server] = states();
    assert_eq!(client, NativePluginBuildState::NoPlugins);
    assert!(
        matches!(&server, NativePluginBuildState::InvalidImage { plugin, reason }
            if plugin == "project-play" && reason.contains("Play server image")),
        "{server:?}"
    );
}

/// A server's build makes its own library of a plugin and none for the editor.
#[test]
fn a_plugin_library_is_measured_for_the_role_that_loads_it() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    write_plugin_project(&project, epoch(10));
    let declaration = project.join("acacia.toml");
    let contents = std::fs::read_to_string(&declaration)
        .unwrap()
        .replace("importers = false", "importers = false, editor = true");
    write_at(&declaration, &contents, epoch(10));
    let server = || native_plugin_build_state(&project, RuntimeRole::Server);
    write_plugin_artifact(&project, epoch(20));
    publish_image(&project, RuntimeRole::Server, epoch(20));
    assert_eq!(
        server(),
        NativePluginBuildState::NeverBuilt {
            plugin: PACKAGE_NAME.to_owned()
        }
    );

    write_role_plugin_artifact(&project, RuntimeRole::Server, epoch(20));
    assert_eq!(server(), NativePluginBuildState::Fresh);
    write_plugin_source(&project, "src/lib.rs", epoch(30));
    write_plugin_artifact(&project, epoch(40));
    assert_eq!(
        server(),
        NativePluginBuildState::Stale {
            plugin: PACKAGE_NAME.to_owned(),
            newest_source: plugin_dir(&project).join("src/lib.rs"),
        }
    );
}

/// The library of a plugin the project ships built is the editor's business
/// alone: a server's build takes no copy of it.
#[test]
fn a_built_library_for_the_editor_asks_nothing_of_a_server() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    write_at(
        &project.join("acacia.toml"),
        "[project]\nname = \"built-library\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n\
         [native_plugins]\n\
         c_plugin = { importers = false, editor = true, \
         library = { x86_64-pc-windows-msvc = \"plugins/c_plugin.dll\" } }\n",
        epoch(10),
    );
    publish_image(&project, RuntimeRole::Server, epoch(20));

    assert!(native_plugin_build_state(&project, RuntimeRole::Client).needs_rebuild());
    assert_eq!(
        native_plugin_build_state(&project, RuntimeRole::Server),
        NativePluginBuildState::Fresh
    );
}

#[test]
fn projects_without_rust_use_the_prebuilt_child_only_for_the_default_selection() {
    let project = tempfile::tempdir().unwrap();
    for packages in ["[]", "[\"acacia-script-cs\"]"] {
        for (switch, needs_image) in [
            ("", false),
            ("linux_x11 = false", false),
            ("node_references = true", false),
            ("parallel = false", true),
            ("node_references = false", true),
            ("audio_hrtf = true", true),
        ] {
            let manifest = format!(
                "[project]\nname = \"managed-play\"\n[engine]\nversion = \"0.1.0\"\n\
                 [engine.packages]\nenabled = {packages}\n[build.features]\n{switch}"
            );
            std::fs::write(project.path().join("acacia.toml"), manifest).unwrap();
            assert_eq!(
                native_plugin_build_state(project.path(), RuntimeRole::Client),
                if needs_image {
                    NativePluginBuildState::NeverBuilt {
                        plugin: "project-play".to_owned(),
                    }
                } else {
                    NativePluginBuildState::NoPlugins
                },
                "{packages}, {switch}",
            );
        }
    }
}
