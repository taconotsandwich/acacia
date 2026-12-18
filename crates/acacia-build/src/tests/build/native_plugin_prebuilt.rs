use super::*;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use acacia_project::native_plugins::TARGET_TRIPLE;

/// The staged path of the plugin `c_plugin`, under its hex-encoded key.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const STAGED: &str = "plugins/635f706c7567696e";

fn write_project(project: &Path, entries: &str) {
    let members = if project.join("gameplay/Cargo.toml").is_file() {
        vec!["gameplay"]
    } else {
        vec![]
    };
    acacia_project::cargo_workspace::write_default(project, &members).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        format!("[project]\nname = 'prebuilt'\n[engine.packages]\nenabled = []\n[native_plugins]\n{entries}\n"),
    )
    .unwrap();
}

/// The public header's C plugin, built for this machine where the manifest
/// lists it, as `plugins/<file>`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn build_c_plugin(project: &Path) -> String {
    let file_name = dylib_filename_for_target("c_plugin", TargetPlatform::detect_host()).unwrap();
    let relative = format!("plugins/{file_name}");
    std::fs::create_dir_all(project.join("plugins")).unwrap();
    let dylib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-dylib");
    let output = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-fvisibility=hidden", "-I"])
        .arg(dylib.join("include"))
        .arg(dylib.join("tests/fixtures/c-plugin/c_plugin.c"))
        .arg("-o")
        .arg(project.join(&relative))
        .output()
        .expect("prebuilt plugin tests require cc");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    relative
}

fn library_entry(libraries: &str) -> String {
    format!("c_plugin = {{ importers = false, library = {{ {libraries} }} }}")
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_built_library_ships_in_dev_and_release_players() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let dir = tempfile::tempdir().unwrap();
        let library = build_c_plugin(dir.path());
        write_project(dir.path(), &library_entry(&format!("{TARGET_TRIPLE} = '{library}'")));
        let mut ctx = BuildContext::new(
            dir.path(),
            profile,
            TargetPlatform::detect_host(),
            RuntimeRole::Client,
            None,
        )
        .unwrap();

        native_plugins::step_build_native_plugins(&mut ctx).unwrap();

        let file_name = Path::new(&library).file_name().unwrap().to_str().unwrap();
        let staged = format!("{STAGED}/{file_name}");
        assert_eq!(
            ctx.native_plugin_outputs,
            std::collections::HashMap::from([("c_plugin".to_owned(), staged.clone())]),
            "{profile:?}"
        );
        assert_eq!(
            std::fs::read(ctx.paths.product_dir().join("data").join(staged)).unwrap(),
            std::fs::read(dir.path().join(&library)).unwrap()
        );
        assert!(ctx.embedded_native_plugins.is_empty());
        assert!(ctx.host_plugins.is_empty());

        // The host loads the staged library in both profiles, and a dev build
        // with the default `hot_reload` also reloads it: its graph links the
        // reload chain and the watcher behind it.
        std::fs::write(
            ctx.paths.product_dir().join("data/catalog.bin"),
            BinaryCatalog::encode(&[], &[]).unwrap(),
        )
        .unwrap();
        let host_dir = ctx.paths.product_dir().join("runtime-host");
        let features = embedded_host::generate_checked_host(
            &ctx,
            &host_dir,
            &ctx.host_plugins,
            &PackedNodeCapabilities::default(),
        )
        .unwrap();
        assert!(
            features.iter().any(|feature| feature == "native-plugin-dylib"),
            "{profile:?}: {features:?}"
        );
        assert_eq!(
            features.iter().any(|feature| feature == "hot-reload"),
            profile == BuildProfile::Dev,
            "{profile:?}: {features:?}"
        );

        // Held to a build that reloads nothing, or ships nothing to load,
        // the same graph names what it links.
        let (name, widening) = match profile {
            BuildProfile::Dev => {
                ctx.manifest.build.features.hot_reload = false;
                ("dev", "hot-reload")
            }
            BuildProfile::Release => {
                ctx.native_plugin_outputs.clear();
                ("release", "native-plugin-dylib")
            }
        };
        let error = cargo_graph::validate_generated_host_graph(&ctx, &host_dir.join("Cargo.toml")).unwrap_err();
        assert!(
            matches!(
                error,
                BuildError::Host(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::HostBuildError::ForbiddenRuntimeWidening {
                            profile: err_profile,
                            forbidden,
                        } if *err_profile == name
                            && *forbidden == format!("feature 'acacia-app::{widening}'")
                    )
            ),
            "unexpected error: {error:?}"
        );
    }
}

#[cfg(not(windows))]
#[test]
fn a_player_target_without_a_library_refuses_the_build() {
    let dir = tempfile::tempdir().unwrap();
    write_project(
        dir.path(),
        &library_entry("x86_64-pc-windows-msvc = 'plugins/c_plugin.dll'"),
    );
    let mut ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Release,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    let error = native_plugins::step_build_native_plugins(&mut ctx).unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::NativePlugin(ref inner)
                if matches!(
                    inner.as_ref(),
                    acacia_project::native_plugins::NativePluginError::MissingPrebuiltLibrary {
                        plugin,
                        target,
                    } if plugin == "c_plugin" && target == ctx.rust_target()
                )
        ),
        "unexpected error: {error:?}"
    );
    assert!(ctx.native_plugin_outputs.is_empty());
}

/// The manifest itself refuses a library listed for iOS, so the case left is
/// a project that ships one for the Mac and builds for iOS.
#[test]
fn a_player_that_links_its_plugins_refuses_a_built_library() {
    let dir = tempfile::tempdir().unwrap();
    write_project(
        dir.path(),
        &library_entry("aarch64-apple-darwin = 'plugins/libc_plugin.dylib'"),
    );
    let mut ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Ios,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    let error = native_plugins::step_build_native_plugins(&mut ctx).unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::LinkedTargetRejectsPrebuiltPlugin {
                        key,
                        target_triple,
                    } if key == "c_plugin" && target_triple == ctx.rust_target()
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_release_player_links_crates_and_ships_built_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let library = build_c_plugin(dir.path());
    let plugin = dir.path().join("gameplay");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname='gameplay'\nversion='0.1.0'\nedition='2021'\n[lib]\ncrate-type=['cdylib', 'rlib']\n",
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "pub fn play() {}\n").unwrap();
    write_project(
        dir.path(),
        &format!(
            "gameplay = {{ path = 'gameplay', importers = false }}\n{}",
            library_entry(&format!("{TARGET_TRIPLE} = '{library}'"))
        ),
    );
    let mut ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Release,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    native_plugins::step_build_native_plugins(&mut ctx).unwrap();

    assert_eq!(ctx.embedded_native_plugins, ["gameplay"]);
    assert_eq!(
        ctx.host_plugins
            .iter()
            .map(|plugin| plugin.key.as_str())
            .collect::<Vec<_>>(),
        ["gameplay"]
    );
    let file_name = Path::new(&library).file_name().unwrap().to_str().unwrap();
    assert_eq!(
        ctx.native_plugin_outputs,
        std::collections::HashMap::from([("c_plugin".to_owned(), format!("{STAGED}/{file_name}"))])
    );
}

#[cfg(all(any(target_os = "linux", target_os = "macos"), feature = "scripting-rs"))]
#[test]
fn dev_embedded_rust_script_project_does_not_stage_rust_scripts_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = dir.path().join("gameplay");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    let facade = acacia_paths::engine_source_root().join("crates/acacia");
    std::fs::write(
        plugin.join("Cargo.toml"),
        format!(
            "[package]\nname='gameplay'\nversion='0.1.0'\nedition='2024'\n\
             [lib]\ncrate-type=['cdylib', 'rlib']\n\
             [dependencies]\nacacia = {{ path = '{}', default-features = false, features = ['std', 'script'] }}\n",
            facade.display()
        ),
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "pub fn play() {}\n").unwrap();
    acacia_project::cargo_workspace::write_default(dir.path(), &["gameplay"]).unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = 'rust-scripts-embedded'\n[engine.packages]\nenabled = ['acacia-script-rs']\n\
         [native_plugins]\ngameplay = { path = 'gameplay', importers = false }\n",
    )
    .unwrap();
    let mut ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    native_plugins::step_build_native_plugins(&mut ctx).unwrap();

    assert!(ctx.native_plugin_script_manifests.is_empty());
    assert!(!ctx.paths.product_dir().join("data/plugins/rust-scripts.json").exists());
}
