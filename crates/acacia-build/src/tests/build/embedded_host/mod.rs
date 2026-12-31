use acacia_project::manifest::BuildReleaseSection;

fn default_profiles() -> String {
    acacia_project::cargo_workspace::profiles_toml(&acacia_paths::engine_source_root()).unwrap()
}

use super::*;
use crate::platform::BuildProfile;

mod asio;

#[test]
fn a_duplicate_export_at_link_time_names_the_linked_plugins() {
    let plugin = |key: &str| EmbeddedNativePlugin {
        key: key.to_owned(),
        package_name: key.to_owned(),
        crate_dir: PathBuf::from("/project/plugins").join(key),
        engine_root: PathBuf::from("/engine"),
        server_feature: false,
        tests_feature: false,
        features: Default::default(),
    };
    let plugins = [plugin("physics"), plugin("audio")];
    let linker_error = "rust-lld: error: multiple definition of `step'";

    let note = duplicate_export_note(linker_error, &plugins);
    assert!(
        note.contains("physics, audio") && note.contains("export the same function name"),
        "{note}"
    );

    assert_eq!(duplicate_export_note("error: mismatched types", &plugins), "");
    assert_eq!(
        duplicate_export_note(linker_error, &plugins[..1]),
        "",
        "one plugin can't collide with another"
    );
}

#[test]
fn portable_test_hosts_generate_the_platform_library_and_runtime_services() {
    for (target, kind, file) in [
        (TargetPlatform::Android, "cdylib", "libacacia_runtime.so"),
        (TargetPlatform::IosSimulator, "staticlib", "libacacia_runtime.a"),
        (TargetPlatform::Web, "cdylib", "acacia_runtime.wasm"),
    ] {
        let text = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &[],
            &["project-tests".into()],
            &default_profiles(),
            RuntimeRole::Client,
            target,
        );
        let manifest: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(manifest["lib"]["crate-type"][0].as_str(), Some(kind));
        assert_eq!(manifest["lib"]["path"].as_str(), Some("src/lib.rs"));
        assert_eq!(manifest["package"]["autobins"].as_bool(), Some(false));
        assert!(manifest.get("bin").is_none());
        if target == TargetPlatform::Web {
            let profile = &manifest["profile"]["web-release"];
            assert_eq!(profile["inherits"].as_str(), Some("release"));
            assert_eq!(profile["opt-level"].as_str(), Some("s"));
            assert_eq!(profile["lto"].as_str(), Some("fat"));
            assert_eq!(profile["codegen-units"].as_integer(), Some(1));
        }
        assert_eq!(manifest["profile"]["web-release"]["inherits"].as_str(), Some("release"));
        let deps = &manifest["dependencies"];
        let host = deps["acacia-test-host"]["features"].as_array().unwrap();
        assert_eq!(host.contains(&"web".into()), target == TargetPlatform::Web);
        assert_eq!(
            deps["acacia-test"]["features"].as_array().unwrap().is_empty(),
            target == TargetPlatform::Web
        );
        assert!(deps.get("acacia-winit").is_none());
        let source = tempfile::tempdir().unwrap();
        let snapshot = tempfile::tempdir().unwrap();
        std::fs::write(source.path().join(file), b"compiled platform library").unwrap();
        snapshot_host_runtime_artifact(target, source.path(), snapshot.path()).unwrap();
        assert_eq!(
            std::fs::read(snapshot.path().join(file)).unwrap(),
            b"compiled platform library"
        );
    }
}

fn plugin() -> EmbeddedNativePlugin {
    EmbeddedNativePlugin {
        key: "ticker".to_string(),
        package_name: "ticker-package".to_string(),
        crate_dir: PathBuf::from("/tmp/ticker"),
        engine_root: PathBuf::from("/engine"),
        server_feature: true,
        tests_feature: true,
        features: Default::default(),
    }
}

#[test]
fn embedded_host_preserves_selected_plugin_features() {
    let mut selected = plugin();
    selected.features.default_features = false;
    selected.features.features = vec!["editor-package-acacia-ui".to_owned()];
    let text = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &[selected],
        &[],
        &default_profiles(),
        RuntimeRole::Client,
        TargetPlatform::Linux,
    );
    let manifest: toml::Value = toml::from_str(&text).unwrap();
    let dependency = &manifest["dependencies"]["project_plugin_0"];
    assert_eq!(dependency["default-features"].as_bool(), Some(false));
    assert_eq!(
        dependency["features"].as_array().unwrap(),
        &[toml::Value::from("editor-package-acacia-ui")]
    );
}

#[test]
fn player_test_graph_selects_only_available_services_and_declared_cases() {
    for managed in [false, true] {
        let mut features = vec!["project-tests".into(), "scripting-rs".into(), "acacia-input".into()];
        if managed {
            features.push("scripting".into());
        }
        let document = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &[plugin()],
            &features,
            &default_profiles(),
            RuntimeRole::Client,
            TargetPlatform::MacOS,
        );
        let document: toml::Value = toml::from_str(&document).unwrap();
        let deps = &document["dependencies"];
        let host = deps["acacia-test-host"]["features"].as_array().unwrap();
        assert!(host.contains(&"player".into()));
        assert!(host.contains(&"input".into()));
        assert_eq!(host.contains(&"managed".into()), managed);
        assert!(!host.contains(&"rendering".into()));
        assert!(!host.contains(&"ui".into()));
        assert_eq!(deps["acacia-test"]["features"][0].as_str(), Some("native"));
        assert_eq!(deps["project_plugin_0"]["features"][0].as_str(), Some("acacia-tests"));
        assert_eq!(deps["acacia-test-host"]["default-features"].as_bool(), Some(false));
    }
    let shipping = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &[plugin()],
        &["scripting-rs".into()],
        &default_profiles(),
        RuntimeRole::Client,
        TargetPlatform::MacOS,
    );
    let shipping: toml::Value = toml::from_str(&shipping).unwrap();
    assert!(shipping["dependencies"].get("acacia-test-host").is_none());
    assert!(shipping["dependencies"].get("acacia-test").is_none());
    assert!(shipping["dependencies"]["project_plugin_0"].get("features").is_none());
    let error = explain_host_error(
        &acacia_paths::engine_source_root(),
        &[],
        BuildError::IO(std::io::Error::other("managed-only build failed")),
    );
    assert!(error.to_string().contains("managed-only build failed"));
}

#[test]
fn embedded_host_layout_tracks_the_build_std_target_requirement() {
    let host_target_dir = Path::new("/project/builds/runtime-host/target");
    let target_triple = "aarch64-apple-darwin";
    let release = BuildReleaseSection::default();
    let uses_host_default_layout = cargo_uses_host_default_layout(true, BuildProfile::Release, &release);
    let layout = embedded_host_cargo_layout(host_target_dir, target_triple, "release", uses_host_default_layout);

    assert!(uses_host_default_layout);
    assert_eq!(layout.cargo_artifact_dir, host_target_dir.join("release"));
    assert_eq!(layout.target_args, None);

    let release = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    let uses_host_default_layout = cargo_uses_host_default_layout(true, BuildProfile::Release, &release);
    let layout = embedded_host_cargo_layout(host_target_dir, target_triple, "release", uses_host_default_layout);

    assert!(!uses_host_default_layout);
    assert_eq!(
        layout.cargo_artifact_dir,
        host_target_dir.join(target_triple).join("release")
    );
    assert_eq!(layout.target_args, Some(["--target", target_triple]));
}

/// The entry point makes the launch values of its own process and boots with
/// them.
fn assert_boots_with_launch_values(rs: &str) {
    assert!(
        rs.contains("let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())?;"),
        "{rs}"
    );
    assert!(
        rs.contains("let boot = acacia_runtime::AppBoot::default().launch_values(values);"),
        "{rs}"
    );
}

#[test]
fn every_client_main_calls_run_native() {
    for feature in ["acacia-window", "acacia-core"] {
        let rs = render_host_main_rs(
            &[plugin()],
            &[feature.to_string()],
            RuntimeRole::Client,
            TargetPlatform::MacOS,
        );
        assert!(rs.contains("extern crate project_plugin_0;"));
        assert!(rs.contains("run_native(boot)"));
        assert_boots_with_launch_values(&rs);
        assert!(!rs.contains("run_headless_once("));
        assert!(!rs.contains("run_server("));
        assert!(!rs.contains("_ACACIA_EMBEDDED_PLUGIN_ANCHORS"));
    }
}

#[test]
fn server_main_runs_the_dedicated_server_loop() {
    let rs = render_host_main_rs(
        &[plugin()],
        &["server".to_string()],
        RuntimeRole::Server,
        TargetPlatform::MacOS,
    );
    assert!(rs.contains("run_server(boot)"));
    assert_boots_with_launch_values(&rs);
    assert!(!rs.contains("run_headless_once("));
    assert!(!rs.contains("run_native("));
}

#[test]
fn test_entries_serve_with_the_launch_values_of_their_process() {
    let entry = |target| render_host_main_rs(&[], &["project-tests".to_string()], RuntimeRole::Client, target);
    let from_process = "acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())";

    let desktop = entry(TargetPlatform::Linux);
    assert!(desktop.contains(from_process), "{desktop}");
    assert!(desktop.contains("run_packaged_player(values)"), "{desktop}");
    assert!(
        !desktop.contains("init_logging"),
        "standard output is the test protocol: {desktop}"
    );

    let ios = entry(TargetPlatform::Ios);
    assert!(ios.contains(from_process), "{ios}");
    assert!(ios.contains("run_packaged_player_tcp(port, None, values)"), "{ios}");

    let android = entry(TargetPlatform::Android);
    assert!(
        android.contains("acacia_runtime::android::launch_values(&android_app, std::env::vars_os())"),
        "{android}"
    );
    assert!(android.contains("prepare_assets(&android_app, &values)"), "{android}");
    assert!(
        android.contains("run_packaged_player_tcp(40123, data_dir, values)"),
        "{android}"
    );

    assert!(!entry(TargetPlatform::Web).contains("launch_values"));
}

#[test]
fn library_hosts_retain_runtime_exports_without_glob_reexports() {
    let retain = "#[used]\nstatic RETAIN_RUNTIME_EXPORTS: fn() = acacia_runtime::retain_cdylib_exports;";
    for target in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
    ] {
        let source = render_host_main_rs(&[plugin()], &[], RuntimeRole::Client, target);
        assert!(
            source.contains("extern crate project_plugin_0;"),
            "{target:?}: {source}"
        );
        assert!(
            !source.contains("::*"),
            "{target:?} library host must not emit a `::*` glob re-export:\n{source}"
        );
        assert!(
            source.contains(retain),
            "{target:?} library host must retain `acacia_runtime::retain_cdylib_exports`:\n{source}"
        );
    }

    let web_tests = render_host_main_rs(
        &[plugin()],
        &["project-tests".to_string()],
        RuntimeRole::Client,
        TargetPlatform::Web,
    );
    assert!(
        !web_tests.contains("::*"),
        "Web test host must not emit a `::*` glob re-export:\n{web_tests}"
    );
    assert!(
        web_tests.contains(retain),
        "Web test host must retain `acacia_runtime::retain_cdylib_exports`:\n{web_tests}"
    );
    assert!(
        web_tests.contains("pub use acacia_test_host::web::WebTestWorker;"),
        "Web test host must export `WebTestWorker`:\n{web_tests}"
    );
}

#[test]
fn cargo_toml_pins_plugin_and_runtime_paths() {
    let toml = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &[plugin()],
        &["acacia-core".to_string(), "scripting-rs".to_string()],
        &default_profiles(),
        RuntimeRole::Client,
        TargetPlatform::MacOS,
    );
    assert!(toml.contains("name = \"acacia-runtime\""));
    assert!(toml.contains("path = \"/engine/crates/acacia-runtime\""));
    let parsed: toml::Value = toml::from_str(&toml).unwrap();
    let dependency = &parsed["dependencies"]["project_plugin_0"];
    assert_eq!(dependency["path"].as_str(), Some("/tmp/ticker"));
    assert_eq!(dependency["package"].as_str(), Some("ticker-package"));
    assert!(!toml.contains("acacia-script-rs ="));
    assert!(toml.contains("\"scripting-rs\""));
    assert!(toml.contains("[profile.release]"));
}

#[test]
fn host_profiles_preserve_project_customizations() {
    let profiles = "[profile.dev]\nopt-level = 2\n[profile.release]\nlto = \"thin\"\ncodegen-units = 7\n";
    let host = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &[plugin()],
        &[],
        profiles,
        RuntimeRole::Client,
        TargetPlatform::MacOS,
    );
    assert!(host.ends_with(profiles));
}

#[test]
fn server_plugin_dependency_is_exact() {
    let toml = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &[plugin()],
        &["server".to_string()],
        &default_profiles(),
        RuntimeRole::Server,
        TargetPlatform::MacOS,
    );
    let parsed: toml::Value = toml::from_str(&toml).unwrap();
    let dependency = &parsed["dependencies"]["project_plugin_0"];
    assert_eq!(dependency["default-features"].as_bool(), Some(false));
    assert_eq!(
        dependency["features"].as_array().unwrap(),
        &[toml::Value::from("server")]
    );
}

#[test]
fn multiple_plugins_are_linked_into_the_same_host_graph() {
    let first = plugin();
    let mut second = plugin();
    second.key = "other".to_owned();
    second.package_name = "other-scripts".to_owned();
    second.crate_dir = PathBuf::from("/tmp/other");
    let plugins = [first, second];
    let source = render_host_main_rs(&plugins, &[], RuntimeRole::Client, TargetPlatform::MacOS);
    assert!(source.contains("extern crate project_plugin_0;"));
    assert!(source.contains("extern crate project_plugin_1;"));
    let manifest = render_host_cargo_toml(
        Path::new("/engine/runtime"),
        &plugins,
        &[],
        &default_profiles(),
        RuntimeRole::Client,
        TargetPlatform::MacOS,
    );
    let manifest: toml::Value = toml::from_str(&manifest).unwrap();
    assert_eq!(
        manifest["dependencies"]["project_plugin_0"]["package"].as_str(),
        Some("ticker-package")
    );
    assert_eq!(
        manifest["dependencies"]["project_plugin_1"]["package"].as_str(),
        Some("other-scripts")
    );
}

#[test]
fn windows_host_exports_only_for_managed_scripting() {
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for (plugins, selected, managed) in [
        (Vec::new(), Vec::new(), false),
        (vec![plugin()], vec!["scripting-rs"], false),
        (Vec::new(), vec!["scripting"], true),
        (vec![plugin()], vec!["scripting-rs", "scripting"], true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let features = selected
            .iter()
            .map(|feature| (*feature).to_string())
            .collect::<Vec<_>>();
        generate_embedded_host_crate(
            &HostCrate {
                engine_root: &acacia_paths::engine_source_root(),
                plugins: &plugins,
                features: &features,
                profiles: &default_profiles(),
                role: RuntimeRole::Client,
                target: TargetPlatform::Windows,
                project_kind: acacia_project::manifest::ProjectKind::Runtime,
            },
            directory.path(),
        )
        .unwrap();
        let binary = directory
            .path()
            .join(format!("build-script{}", std::env::consts::EXE_SUFFIX));
        let compiled = std::process::Command::new(&compiler)
            .args(["--edition=2021", "--crate-name", "embedded_host_build_script"])
            .arg(directory.path().join("build.rs"))
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "generated build script did not compile for {selected:?}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let output = std::process::Command::new(&binary)
            .env("CARGO_CFG_TARGET_OS", "windows")
            .env("CARGO_CFG_TARGET_ENV", "gnu")
            .env("OUT_DIR", directory.path())
            .env_remove("CARGO_FEATURE_SCRIPTING")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "generated build script failed for {selected:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let exports = directory.path().join("exports.ver");
        let version_script = format!(
            "cargo:rustc-link-arg-bin=acacia-runtime=--version-script={}",
            exports.display()
        );
        let mut expected = vec!["cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS"];
        if managed {
            expected.push("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols");
            expected.push("cargo:rustc-link-arg-bin=acacia-runtime=-Xlinker");
            expected.push(&version_script);
            assert_eq!(std::fs::read_to_string(&exports).unwrap(), "{ local: _R*; _Z*; };\n");
        } else {
            assert!(!exports.exists());
        }
        expected.push("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--no-gc-sections");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), expected, "{selected:?}");
    }
}

#[test]
fn linux_tool_host_adds_bundle_native_rpath_and_runtime_host_omits_it() {
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for (kind, expects_rpath) in [
        (acacia_project::manifest::ProjectKind::Tool, true),
        (acacia_project::manifest::ProjectKind::Runtime, false),
    ] {
        let directory = tempfile::tempdir().unwrap();
        generate_embedded_host_crate(
            &HostCrate {
                engine_root: &acacia_paths::engine_source_root(),
                plugins: &[],
                features: &["scripting-rs".to_string()],
                profiles: &default_profiles(),
                role: RuntimeRole::Client,
                target: TargetPlatform::Linux,
                project_kind: kind,
            },
            directory.path(),
        )
        .unwrap();
        let binary = directory
            .path()
            .join(format!("build-script{}", std::env::consts::EXE_SUFFIX));
        let compiled = std::process::Command::new(&compiler)
            .args(["--edition=2021", "--crate-name", "embedded_host_build_script"])
            .arg(directory.path().join("build.rs"))
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "generated build script did not compile for {kind:?}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let output = std::process::Command::new(&binary)
            .env("CARGO_CFG_TARGET_OS", "linux")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "generated build script failed for {kind:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let mut expected = vec![
            "cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS",
            "cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic",
        ];
        if expects_rpath {
            expected.push("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,-rpath,$ORIGIN/../lib");
        }
        assert_eq!(stdout.lines().collect::<Vec<_>>(), expected, "{kind:?}");
    }
}

#[test]
fn an_expired_build_deadline_stops_both_host_stages_before_cargo_builds() {
    let dir = tempfile::tempdir().unwrap();
    acacia_project::cargo_workspace::write_default(dir.path(), &[]).unwrap();
    std::fs::write(
        dir.path().join("deadline.acaprj"),
        "[project]\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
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
    std::fs::create_dir_all(ctx.paths.product_dir().join("data")).unwrap();
    std::fs::write(
        ctx.paths.product_dir().join("data/catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let capabilities = PackedNodeCapabilities::default();
    let host_dir = ctx.paths.product_dir().join("runtime-host");
    let features = generate_checked_host(&ctx, &host_dir, &[], &capabilities).unwrap();
    ctx.process_deadline = Some(std::time::Instant::now() - std::time::Duration::from_millis(1));

    let expired = |result: Result<PathBuf, BuildError>| {
        let Err(BuildError::Process(failure)) = result else {
            panic!("the host stage ran past the build deadline: {result:?}");
        };
        assert_eq!(failure.kind, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
    };
    expired(compile_checked_host(&ctx, &host_dir, &features, &[], None));
    expired(compile_embedded_host_runtime(&mut ctx, &[], None, &capabilities));
}

#[test]
fn an_installed_build_hosts_the_runtime_and_lockfile_of_its_engine_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = acacia_paths::install::Bundle::prefix(dir.path().join("tree"));
    std::fs::create_dir_all(bundle.resources_dir()).unwrap();
    std::fs::write(
        bundle
            .resources_dir()
            .join(acacia_paths::install::INSTALL_IDENTITY_FILE),
        b"{}",
    )
    .unwrap();
    let snapshot = bundle.engine_source_dir();
    std::fs::create_dir_all(&snapshot).unwrap();
    std::fs::write(snapshot.join(acacia_paths::install::INSTALL_IDENTITY_FILE), b"{}").unwrap();
    let snapshot_lock = b"# the snapshot's lockfile\nversion = 4\n";
    std::fs::write(snapshot.join("Cargo.lock"), snapshot_lock).unwrap();
    let project = dir.path().join("game");
    std::fs::create_dir_all(&project).unwrap();
    acacia_project::cargo_workspace::write_default(&project, &[]).unwrap();
    std::fs::write(
        project.join("installed.acaprj"),
        "[project]\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut ctx = BuildContext::new(
        &project,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.engine_source_root = snapshot.clone();
    std::fs::create_dir_all(ctx.paths.data_dir()).unwrap();
    std::fs::write(
        ctx.paths.data_dir().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let host_dir = ctx.paths.runtime_host_dir();

    write_host_crate(&ctx, &host_dir, &[], &PackedNodeCapabilities::default()).unwrap();

    let manifest: toml::Value = toml::from_str(&std::fs::read_to_string(host_dir.join("Cargo.toml")).unwrap()).unwrap();
    assert_eq!(
        manifest["dependencies"]["acacia-runtime"]["path"].as_str(),
        Some(snapshot.join("crates").join("acacia-runtime").to_str().unwrap())
    );
    assert_eq!(std::fs::read(host_dir.join("Cargo.lock")).unwrap(), snapshot_lock);

    let linked = EmbeddedNativePlugin {
        engine_root: dir.path().join("linked-engine"),
        ..plugin()
    };
    write_host_crate(&ctx, &host_dir, &[linked], &PackedNodeCapabilities::default()).unwrap();

    let manifest: toml::Value = toml::from_str(&std::fs::read_to_string(host_dir.join("Cargo.toml")).unwrap()).unwrap();
    assert_eq!(
        manifest["dependencies"]["acacia-runtime"]["path"].as_str(),
        dir.path().join("linked-engine/crates/acacia-runtime").to_str(),
        "the host names the engine as its plugins do"
    );
    assert_eq!(std::fs::read(host_dir.join("Cargo.lock")).unwrap(), snapshot_lock);
}

#[cfg(unix)]
#[test]
fn the_host_lockfile_from_a_read_only_engine_source_is_writable() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("engine");
    let host_dir = dir.path().join("host");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::create_dir_all(&host_dir).unwrap();
    std::fs::write(engine.join("Cargo.lock"), b"version = 4\n").unwrap();
    std::fs::set_permissions(engine.join("Cargo.lock"), std::fs::Permissions::from_mode(0o444)).unwrap();

    copy_workspace_cargo_lock(&engine, &host_dir).unwrap();

    let lock = host_dir.join("Cargo.lock");
    assert_eq!(std::fs::read(&lock).unwrap(), b"version = 4\n");
    assert_ne!(
        std::fs::metadata(&lock).unwrap().permissions().mode() & 0o200,
        0,
        "Cargo must be able to update the host lockfile"
    );
}

#[test]
fn counting_allocator_is_installed_only_in_test_player_hosts() {
    for target in [
        TargetPlatform::Linux,
        TargetPlatform::MacOS,
        TargetPlatform::Windows,
        TargetPlatform::Android,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
    ] {
        for role in [RuntimeRole::Client, RuntimeRole::Server] {
            let shipped = render_host_main_rs(&[], &["scripting-rs".into()], role, target);
            assert!(
                !shipped.contains("CountingAllocator") && !shipped.contains("global_allocator"),
                "shipped {role:?} host for {target:?} must not install CountingAllocator"
            );
        }
        let test_entry = render_host_main_rs(&[], &["project-tests".into()], RuntimeRole::Client, target);
        assert!(
            test_entry.contains("#[global_allocator]")
                && test_entry.contains("acacia_test::engine::ProcessCountingAllocator"),
            "test worker host for {target:?} must install ProcessCountingAllocator"
        );
    }

    let temp = tempfile::tempdir().unwrap();
    let plugin_dir = temp.path().join("custom_alloc");
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(
        plugin_dir.join("src/lib.rs"),
        "#[global_allocator]\nstatic PROJECT_ALLOC: std::alloc::System = std::alloc::System;\n",
    )
    .unwrap();
    let mut custom_plugin = plugin();
    custom_plugin.crate_dir = plugin_dir;
    let skipped_entry = render_host_main_rs(
        &[custom_plugin],
        &["project-tests".into()],
        RuntimeRole::Client,
        TargetPlatform::Linux,
    );
    assert!(
        !skipped_entry.contains("static TEST_ALLOCATOR")
            && !skipped_entry.lines().any(|line| line.trim() == "#[global_allocator]"),
        "test worker host must skip #[global_allocator] when a project plugin defines one: {skipped_entry}"
    );
    assert!(
        skipped_entry.contains("record_omission_reason")
            && skipped_entry.contains("ticker-package")
            && skipped_entry.contains("src/lib.rs"),
        "test worker host must record the plugin crate and file in record_omission_reason: {skipped_entry}"
    );

    let note = duplicate_export_note(
        "error[E0152]: found duplicate lang item `global_allocator`",
        &[plugin()],
    );
    assert!(
        note.contains("ProcessCountingAllocator") && note.contains("removing #[global_allocator]"),
        "{note}"
    );
    assert!(
        !note.contains("#[cfg(not(feature = \"acacia-tests\"))]"),
        "E0152 advice must not suggest cfg-gating a plugin's own #[global_allocator]: {note}"
    );
}
