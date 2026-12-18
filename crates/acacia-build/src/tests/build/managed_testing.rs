use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

fn project() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[project]\nname = \"managed-tests\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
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
        project_dir.join("acacia.toml"),
        "[project]\nname = \"managed-tests\"\n[engine]\nversion = \"0.1.0\"\n\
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
fn an_installed_build_writes_its_engine_and_test_api_builds_under_the_engine_output_root() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = crate::build::tests::fake_engine_snapshot(&dir.path().join("tree"));
    let project = dir.path().join("game");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"installed\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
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
    let testing_dll = build_test_api_assembly(&context, &engine_dll, "", "Testing").unwrap();

    assert_eq!(
        crate::build::tests::file_inventory(&snapshot),
        snapshot_files,
        "an installed build wrote into its engine snapshot"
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
