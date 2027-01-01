use super::*;
use crate::build::dotnet_output::{browser_engine_settings, game_engine_settings, script_engine_settings};
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

fn project() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("managed-tests.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    directory
}

#[cfg(feature = "scripting")]
#[test]
fn managed_test_build_publishes_editor_script_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let project_dir = dunce::canonicalize(directory.path()).unwrap();
    std::fs::write(
        project_dir.join("managed-tests.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let csproj = acacia_project::scaffold::ensure_csproj(&project_dir, "managed-tests").unwrap();
    std::fs::write(
        csproj.with_file_name("EditorProbe.cs"),
        "internal static class EditorProbe {
            internal static bool IsPlaying => Acacia.Editor.EditorApplication.IsPlaying;
        }",
    )
    .unwrap();

    let scripts = compile_managed_project_tests(
        &project_dir,
        &Arc::new(AtomicBool::new(false)),
        Instant::now() + Duration::from_secs(300),
    )
    .unwrap();

    assert_eq!(scripts, acacia_paths::editor_scripts_native_dir(&project_dir));
    let list = acacia_paths::editor_script_metadata_assembly_list(&project_dir);
    let entries = std::fs::read_to_string(&list)
        .unwrap_or_else(|error| panic!("could not read editor assembly list {}: {error}", list.display()));
    let entry_assembly = acacia_project::scaffold::csproj_assembly_name(&csproj);
    let dll = scripts.join(format!("{entry_assembly}.dll"));
    assert!(entries.lines().any(|entry| Path::new(entry) == dll));
    assert!(scripts.join("Acacia.Editor.dll").is_file());
    assert!(scripts.join("script_fields.rs").is_file());
    let cache_dir = acacia_paths::project_cache_dir(&project_dir);
    assert!(!cache_dir.join("script-metadata/game-assemblies.txt").exists());
    assert!(!cache_dir.join("script-metadata/rust/script_fields.rs").exists());
}

#[test]
fn native_only_test_build_clears_stale_managed_payload_without_a_managed_project() {
    let directory = project();
    let output = acacia_paths::editor_scripts_native_dir(directory.path());
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("Acacia.Testing.dll"), "old test SDK").unwrap();
    std::fs::write(output.join("Game.dll"), "old gameplay assembly").unwrap();
    let built = compile_managed_project_tests(
        directory.path(),
        &Arc::new(AtomicBool::new(false)),
        Instant::now() + Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(built, dunce::canonicalize(&output).unwrap());
    assert_eq!(std::fs::read_dir(output).unwrap().count(), 0);
    assert!(!directory.path().join("Directory.Build.props").exists());
}

#[test]
fn cancellation_preserves_the_previous_managed_payload_before_setup() {
    for (canceled, deadline, expected) in [
        (
            true,
            Instant::now() + Duration::from_secs(30),
            ProcessRunErrorKind::Canceled,
        ),
        (
            false,
            Instant::now() - Duration::from_millis(1),
            ProcessRunErrorKind::Deadline,
        ),
    ] {
        let directory = project();
        let output = acacia_paths::editor_scripts_native_dir(directory.path());
        std::fs::create_dir_all(&output).unwrap();
        let previous = output.join("Game.dll");
        std::fs::write(&previous, "previous complete assembly").unwrap();
        let failure = compile_managed_project_tests(directory.path(), &Arc::new(AtomicBool::new(canceled)), deadline)
            .unwrap_err();
        let BuildError::Process(failure) = failure else {
            panic!("lost build cancellation kind");
        };
        assert_eq!(failure.kind, expected);
        assert!(failure.cleanup_complete);
        assert_eq!(std::fs::read_to_string(previous).unwrap(), "previous complete assembly");
    }
}

#[test]
fn the_engine_and_test_api_builds_restore_under_the_engine_output_root_and_never_in_the_engine_source() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = crate::build::tests::fake_engine_snapshot(&dir.path().join("tree"));
    let project = dir.path().join("game");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("installed.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut context = BuildContext::new(
        &project,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    context.engine_source_root = snapshot.clone();
    context.engine_output_root = dir.path().join("cache/engine/snapshot");
    let snapshot_files = crate::build::tests::file_inventory(&snapshot);
    let settings = game_engine_settings("");

    let output = DotnetOutput::acquire(&context, &settings).unwrap();
    let engine_dll = super::super::managed::build_managed_engine_dll(&context, "Debug", &output).unwrap();
    drop(output);
    let testing_dll = build_test_api_assembly(&context, &engine_dll, &settings, "Testing").unwrap();

    assert_eq!(
        crate::build::tests::file_inventory(&snapshot),
        snapshot_files,
        "a build wrote into its engine source"
    );
    let root = settings.output_root(&context.engine_output_root);
    for project in ["Acacia.Engine", "Acacia.Testing"] {
        assert!(
            root.join("obj").join(project).join("project.assets.json").is_file(),
            "{project} did not restore under {}",
            root.display()
        );
    }
    assert!(
        engine_dll.starts_with(context.paths.product_dir()),
        "{}",
        engine_dll.display()
    );
    assert!(
        testing_dll.starts_with(context.paths.product_dir()),
        "{}",
        testing_dll.display()
    );
}

#[test]
fn a_browser_build_compiles_its_test_api_for_the_browser() {
    let dir = tempfile::tempdir().unwrap();
    let project = project();
    let mut context = BuildContext::new(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    context.use_test_host(TestBuildHost::Player);
    context.engine_source_root = crate::build::tests::fake_engine_snapshot(&dir.path().join("tree"));
    context.engine_output_root = dir.path().join("cache/engine/snapshot");
    let native = dir.path().join("lib/dotnet");
    std::fs::create_dir_all(&native).unwrap();
    std::fs::write(native.join("Acacia.Testing.dll"), b"NativeOnlyMarker").unwrap();
    let settings = browser_engine_settings("");

    let engine_dll = crate::build::web_managed::build_browser_engine_dll(&context, "Debug").unwrap();
    for source in [
        ManagedToolSource::Checkout,
        ManagedToolSource::Install(native.clone()),
        ManagedToolSource::EngineDir(native),
    ] {
        context.managed_tool_source = source;
        let assemblies = prepare_test_assemblies(&context, &engine_dll, &settings).unwrap();

        let library = std::fs::read(&assemblies.testing_dll).unwrap();
        let holds = |name: &str| library.windows(name.len()).any(|bytes| bytes == name.as_bytes());
        assert!(holds("TestingMarker"));
        assert!(
            holds("ScriptHarness") && holds("UnsupportedOSPlatformAttribute"),
            "the browser test API lost the harness type a test names, or its mark"
        );
        assert!(
            !holds("NativeOnlyMarker"),
            "the test API was compiled for a native player"
        );
        assert_eq!(assemblies.editor_dll, None);
    }
    assert!(
        !game_engine_settings("")
            .output_root(&context.engine_output_root)
            .exists(),
        "a browser test build wrote into the native player's output root"
    );
}

#[test]
fn the_test_assemblies_come_from_the_managed_tool_source_and_only_a_checkout_builds_them() {
    let dir = tempfile::tempdir().unwrap();
    let project = project();
    let mut context = BuildContext::new(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    context.use_test_host(TestBuildHost::App);
    context.engine_source_root = dir.path().join("no-engine-source");
    context.engine_output_root = dir.path().join("cache/engine/snapshot");
    let prebuilt = dir.path().join("lib/dotnet");
    std::fs::create_dir_all(&prebuilt).unwrap();
    for assembly in ["Acacia.Testing.dll", "Acacia.Editor.dll"] {
        std::fs::write(prebuilt.join(assembly), assembly).unwrap();
    }
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    let settings = script_engine_settings("", context.test_host);

    for source in [
        ManagedToolSource::EngineDir(prebuilt.clone()),
        ManagedToolSource::Install(prebuilt.clone()),
    ] {
        context.managed_tool_source = source;
        let assemblies = prepare_test_assemblies(&context, &engine_dll, &settings).unwrap();
        assert_eq!(assemblies.testing_dll, prebuilt.join("Acacia.Testing.dll"));
        assert_eq!(assemblies.editor_dll, Some(prebuilt.join("Acacia.Editor.dll")));
    }
    assert!(
        !context.engine_output_root.exists(),
        "a source that ships its test assemblies built one"
    );

    let only_testing = dir.path().join("testing-only");
    std::fs::create_dir_all(&only_testing).unwrap();
    std::fs::write(only_testing.join("Acacia.Testing.dll"), b"testing").unwrap();
    for (source, missing) in [
        (
            ManagedToolSource::EngineDir(dir.path().join("empty")),
            dir.path().join("empty/Acacia.Testing.dll"),
        ),
        (
            ManagedToolSource::Install(only_testing.clone()),
            only_testing.join("Acacia.Editor.dll"),
        ),
    ] {
        context.managed_tool_source = source;
        let Err(BuildError::ManagedBuild(error)) = prepare_test_assemblies(&context, &engine_dll, &settings) else {
            panic!("a source without its test assemblies prepared some");
        };
        assert!(
            matches!(*error, crate::error::ManagedBuildError::TestAssemblyNotFound { ref path } if *path == missing),
            "{error}"
        );
    }

    context.managed_tool_source = ManagedToolSource::Checkout;
    assert!(prepare_test_assemblies(&context, &engine_dll, &settings).is_err());
    assert!(
        context.engine_output_root.exists(),
        "a checkout did not build its test assemblies"
    );
}

#[test]
fn a_player_test_build_takes_no_editor_assembly_from_a_prebuilt_source() {
    let dir = tempfile::tempdir().unwrap();
    let project = project();
    let mut context = BuildContext::new(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    context.use_test_host(TestBuildHost::Player);
    std::fs::write(dir.path().join("Acacia.Testing.dll"), b"testing").unwrap();
    context.managed_tool_source = ManagedToolSource::Install(dir.path().to_path_buf());

    let assemblies = prepare_test_assemblies(
        &context,
        &dir.path().join("Acacia.Engine.dll"),
        &game_engine_settings(""),
    )
    .unwrap();
    assert_eq!(assemblies.testing_dll, dir.path().join("Acacia.Testing.dll"));
    assert_eq!(assemblies.editor_dll, None);
}
