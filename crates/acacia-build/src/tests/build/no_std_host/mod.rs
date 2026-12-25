use super::*;
use crate::platform::BuildProfile;
use acacia_asset::RuntimeRole;
use acacia_engine_packages::resolve_engine_packages;
use acacia_project::manifest::BuildReleaseSection;

fn plugin() -> EmbeddedNativePlugin {
    EmbeddedNativePlugin {
        key: "scripts".to_string(),
        package_name: "game-scripts".to_string(),
        crate_dir: PathBuf::from("/project/assets/scripts/rust"),
        engine_root: PathBuf::from("/engine"),
        server_feature: false,
        tests_feature: false,
        features: Default::default(),
    }
}

fn desktop_spec(plugin: Option<EmbeddedNativePlugin>) -> NoStdHostSpec {
    NoStdHostSpec {
        shape: NoStdHostShape::DesktopShell,
        plugins: plugin.into_iter().collect(),
        acacia_boot_dir: PathBuf::from("/engine/crates/acacia-boot"),
        triple: "aarch64-apple-darwin".to_string(),
        profiles: "[profile.dev]\npanic = \"abort\"\n[profile.release]\nopt-level = 3\nlto = \"thin\"\ncodegen-units = 1\nstrip = \"symbols\"\npanic = \"abort\"\n".into(),
        heap_bytes: 8 * 1024 * 1024,
        features: vec!["desktop".to_string(), "tracing-max-off".to_string()],
    }
}

fn bare_spec(plugin: Option<EmbeddedNativePlugin>, heap_bytes: u64) -> NoStdHostSpec {
    NoStdHostSpec {
        shape: NoStdHostShape::BareStaticlib,
        plugins: plugin.into_iter().collect(),
        acacia_boot_dir: PathBuf::from("/engine/crates/acacia-boot"),
        triple: "aarch64-unknown-none".to_string(),
        profiles: "[profile.dev]\npanic = \"abort\"\n[profile.release]\nopt-level = 3\nlto = \"thin\"\ncodegen-units = 1\nstrip = \"symbols\"\npanic = \"abort\"\n".into(),
        heap_bytes,
        features: vec!["bare".to_string(), "tracing-max-off".to_string()],
    }
}

#[test]
fn desktop_heap_bytes_note_only_applies_to_explicit_desktop_heap_sizes() {
    assert!(should_note_desktop_heap_bytes(NoStdHostShape::DesktopShell, Some(4096)));
    assert!(!should_note_desktop_heap_bytes(NoStdHostShape::DesktopShell, None));
    assert!(!should_note_desktop_heap_bytes(
        NoStdHostShape::BareStaticlib,
        Some(4096)
    ));
}

#[test]
fn desktop_release_build_std_layout_uses_an_explicit_target() {
    let host_target_dir = Path::new("/project/builds/runtime-host/target");
    let target_triple = "aarch64-apple-darwin";
    let release = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    let layout = embedded_host_cargo_layout(
        host_target_dir,
        target_triple,
        "release",
        cargo_uses_host_default_layout(true, BuildProfile::Release, &release),
    );

    assert_eq!(
        layout.cargo_artifact_dir,
        host_target_dir.join(target_triple).join("release")
    );
    assert_eq!(layout.target_args, Some(["--target", target_triple]));
}

#[test]
fn desktop_release_without_build_std_uses_the_host_default_layout() {
    let host_target_dir = Path::new("/project/builds/runtime-host/target");
    let target_triple = "aarch64-apple-darwin";
    let release = BuildReleaseSection::default();
    let layout = embedded_host_cargo_layout(
        host_target_dir,
        target_triple,
        "release",
        cargo_uses_host_default_layout(true, BuildProfile::Release, &release),
    );

    assert_eq!(layout.cargo_artifact_dir, host_target_dir.join("release"));
    assert_eq!(layout.target_args, None);
}

#[test]
fn bare_layout_uses_an_explicit_target_regardless_of_build_std() {
    let host_target_dir = Path::new("/project/builds/runtime-host/target");
    let target_triple = "aarch64-unknown-none";

    for build_std in [false, true] {
        let release = BuildReleaseSection {
            build_std,
            ..BuildReleaseSection::default()
        };
        let layout = embedded_host_cargo_layout(
            host_target_dir,
            target_triple,
            "release",
            cargo_uses_host_default_layout(false, BuildProfile::Release, &release),
        );

        assert_eq!(
            layout.cargo_artifact_dir,
            host_target_dir.join(target_triple).join("release")
        );
        assert_eq!(layout.target_args, Some(["--target", target_triple]));
    }
}

#[test]
fn desktop_shell_cargo_toml_links_boot_and_plugin_without_the_std_runtime() {
    let manifest = render::cargo_toml(&desktop_spec(Some(plugin())));

    assert!(manifest.contains("name = \"acacia-runtime-host\""));
    assert!(manifest.contains("name = \"acacia-runtime\""));
    assert!(manifest.contains(
        "acacia-boot = { path = \"/engine/crates/acacia-boot\", default-features = false, features = [\"desktop\", \"tracing-max-off\"] }"
    ));
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();
    let dependency = &parsed["dependencies"]["project_plugin_0"];
    assert_eq!(dependency["path"].as_str(), Some("/project/assets/scripts/rust"));
    assert_eq!(dependency["package"].as_str(), Some("game-scripts"));
    assert_eq!(dependency["default-features"].as_bool(), Some(false));
    assert!(!manifest.contains("acacia-runtime ="));
    assert!(!manifest.contains("build ="));
}

#[test]
fn desktop_shell_main_is_no_std_no_main_and_links_the_plugin() {
    let main = render::main_rs(&[plugin()]);

    assert!(main.starts_with("#![no_std]\n#![no_main]\n"));
    assert!(main.contains("extern crate project_plugin_0;"));
    assert!(!main.contains("acacia_host_scripts_manifest"));
    assert!(!main.contains("_acacia_scripts"));
    assert!(main.contains("/// # Safety\n"));
    assert!(main.contains("pub unsafe extern \"C\" fn main(argc"));
    assert!(main.contains("unsafe { acacia_boot::shell_libc::run(argc, argv) }"));
}

#[test]
fn host_without_scripts_links_no_plugin_crate() {
    let main = render::main_rs(&[]);

    assert!(!main.contains("game_scripts"));
    assert!(!main.contains("acacia_host_scripts_manifest"));
    assert!(main.contains("pub unsafe extern \"C\" fn main(argc"));
    assert!(main.contains("unsafe { acacia_boot::shell_libc::run(argc, argv) }"));
}

#[test]
fn bare_cargo_toml_declares_staticlib_and_linkcheck() {
    let manifest = render::cargo_toml(&bare_spec(Some(plugin()), 8 * 1024 * 1024));

    assert!(manifest.contains("[lib]\nname = \"acacia_host\"\ncrate-type = [\"staticlib\", \"rlib\"]"));
    assert!(
        manifest
            .contains("[[bin]]\nname = \"acacia-runtime-linkcheck\"\npath = \"src/bin/acacia-runtime-linkcheck.rs\"")
    );
    assert!(manifest.contains(
        "acacia-boot = { path = \"/engine/crates/acacia-boot\", default-features = false, features = [\"bare\", \"tracing-max-off\"] }"
    ));
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();
    let dependency = &parsed["dependencies"]["project_plugin_0"];
    assert_eq!(dependency["path"].as_str(), Some("/project/assets/scripts/rust"));
    assert_eq!(dependency["package"].as_str(), Some("game-scripts"));
    assert_eq!(dependency["default-features"].as_bool(), Some(false));
}

#[test]
fn bare_lib_sizes_the_arena_from_heap_bytes() {
    let lib = render::lib_rs(&bare_spec(Some(plugin()), 1_234_567));

    assert_eq!(
        lib,
        "#![no_std]\n\
extern crate project_plugin_0;\n\
const ACACIA_HOST_HEAP_BYTES: usize = 1234567;\n\
#[global_allocator]\n\
static ACACIA_HOST_HEAP: acacia_boot::ArenaAllocator<ACACIA_HOST_HEAP_BYTES> = acacia_boot::ArenaAllocator::new();\n"
    );
}

#[test]
fn bare_linkcheck_defines_start_and_stub_hooks() {
    let linkcheck = render::linkcheck_rs();

    assert!(linkcheck.starts_with("#![no_std]\n#![no_main]\nextern crate acacia_host;"));
    assert!(
        linkcheck.contains("use acacia_boot::shell_bare::{acacia_host_init, acacia_host_shutdown, acacia_host_tick};")
    );
    assert!(linkcheck.contains("extern \"C\" fn acacia_host_on_panic("));
    assert!(linkcheck.contains("extern \"C\" fn acacia_host_log("));
    assert!(linkcheck.contains("extern \"C\" fn _start() -> !"));
    assert!(linkcheck.contains("unsafe { acacia_host_init(core::ptr::null(), 0, core::ptr::null()) }"));
    assert!(linkcheck.contains("acacia_host_tick(0)"));
    assert!(linkcheck.contains("acacia_host_shutdown()"));
    // The init call is the only unsafe operation the generated linkcheck makes.
    assert_eq!(
        linkcheck.replace("#[unsafe(no_mangle)]", "").matches("unsafe").count(),
        1
    );
}

#[test]
fn no_std_features_reject_std_only_packages() {
    let packages = resolve_engine_packages(["acacia-script-cs"]).unwrap();
    let error = no_std_host_cargo_features(&packages, NoStdHostShape::DesktopShell, "handheld").unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::NoStdUnsupportedEnginePackage {
                        host_profile,
                        package,
                        enabled_by,
                    } if host_profile == "handheld"
                        && package == "acacia-script-cs"
                        && enabled_by.is_empty()
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn no_std_features_name_the_root_of_a_transitive_std_only_package() {
    let packages = resolve_engine_packages(["acacia-rendering2d"]).unwrap();
    let error = no_std_host_cargo_features(&packages, NoStdHostShape::DesktopShell, "handheld").unwrap_err();

    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::NoStdUnsupportedEnginePackage {
                        host_profile,
                        package,
                        enabled_by,
                    } if host_profile == "handheld"
                        && package == "acacia-rendering"
                        && enabled_by == &["acacia-rendering2d"]
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn no_std_features_map_script_rs_and_shape() {
    let packages = resolve_engine_packages(["acacia-script-rs"]).unwrap();

    assert_eq!(
        no_std_host_cargo_features(&packages, NoStdHostShape::DesktopShell, "handheld").unwrap(),
        ["desktop", "tracing-max-off"]
    );
    assert_eq!(
        no_std_host_cargo_features(&packages, NoStdHostShape::BareStaticlib, "handheld").unwrap(),
        ["bare", "tracing-max-off"]
    );
}

#[test]
fn only_bare_builds_pin_the_host_profile_target() {
    assert_eq!(
        profile_pinned_triple(TargetPlatform::Bare, Some("aarch64-unknown-none")),
        Some("aarch64-unknown-none")
    );
    assert_eq!(
        profile_pinned_triple(TargetPlatform::MacOS, Some("aarch64-unknown-none")),
        None
    );
    assert_eq!(
        profile_pinned_triple(TargetPlatform::Linux, Some("aarch64-unknown-none")),
        None
    );
}

#[test]
fn generated_no_std_crate_has_no_build_script() {
    let temp = tempfile::tempdir().unwrap();
    let host_dir = temp.path().join("runtime-host");
    std::fs::create_dir_all(&host_dir).unwrap();
    std::fs::write(host_dir.join("build.rs"), "fn main() {}\n").unwrap();

    generate_no_std_host_crate(&acacia_paths::engine_source_root(), &desktop_spec(None), &host_dir).unwrap();

    assert!(host_dir.join("Cargo.toml").is_file());
    assert!(host_dir.join("src/main.rs").is_file());
    assert!(!host_dir.join("build.rs").exists());
}

#[cfg(unix)]
#[test]
fn the_host_build_stops_on_the_builds_flag_and_names_its_own_failures() {
    use std::process::Command;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = 'host-build'\n[engine.packages]\nenabled = []\n",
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

    run_host_build(&ctx, &mut Command::new("true")).unwrap();
    let failed = run_host_build(&ctx, Command::new("sh").args(["-c", "exit 7"])).unwrap_err();
    assert!(
        matches!(
            failed,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::NoStdHostCargoBuildNonZeroExit { status } if status.code() == Some(7)
                )
        ),
        "unexpected error: {failed:?}"
    );
    let missing = run_host_build(&ctx, &mut Command::new(dir.path().join("no-such-cargo"))).unwrap_err();
    assert!(
        matches!(
            missing,
            BuildError::Host(ref inner)
                if matches!(inner.as_ref(), crate::error::HostBuildError::NoStdHostCargoBuildSpawn(_))
        ),
        "unexpected error: {missing:?}"
    );

    let canceled = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    ctx.process_cancellation = Some(Arc::clone(&canceled));
    let started = dir.path().join("started");
    let watcher = std::thread::spawn({
        let (started, finished) = (started.clone(), Arc::clone(&finished));
        move || {
            while !started.exists() && !finished.load(Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            canceled.store(true, Ordering::Release);
        }
    });
    let result = run_host_build(
        &ctx,
        Command::new("sh")
            .args(["-c", "printf ready > \"$0\"; sleep 30 & wait"])
            .arg(&started),
    );
    finished.store(true, Ordering::Release);
    watcher.join().unwrap();
    assert!(started.exists(), "the host build did not start: {result:?}");
    assert!(result.unwrap_err().is_canceled());
}

#[test]
fn host_command_configures_runtime_build_env_only_for_desktop_shell() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = 'env-test'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let engine = dir.path().join("engine");
    std::fs::create_dir_all(&engine).unwrap();
    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Ios,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    let desktop = host_command(
        &ctx,
        &engine,
        &dir.path().join("host"),
        &dir.path().join("target"),
        NoStdHostShape::DesktopShell,
        true,
        None,
    )
    .unwrap();
    assert!(
        desktop
            .get_envs()
            .any(|(key, value)| key == "IPHONEOS_DEPLOYMENT_TARGET" && value.is_some())
    );

    let bare = host_command(
        &ctx,
        &engine,
        &dir.path().join("host"),
        &dir.path().join("target"),
        NoStdHostShape::BareStaticlib,
        true,
        None,
    )
    .unwrap();
    assert!(!bare.get_envs().any(|(key, _)| key == "IPHONEOS_DEPLOYMENT_TARGET"));
}
