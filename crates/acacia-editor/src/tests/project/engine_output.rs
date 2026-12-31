fn held_output_root() -> (tempfile::TempDir, PathBuf, impl Sized) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("target/dotnet/filtered/key");
    let held = acacia_scripting_build::lock_engine_output_root(&root, None, &|| false).unwrap();
    (directory, root, held)
}

#[test]
fn a_build_waits_for_an_output_root_until_its_holder_drops() {
    let (_directory, root, held) = held_output_root();
    let waiting = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| lock_output_root(&BuildCancelHandle::new(), &root).map(|_| ()));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!waiting.is_finished(), "a build took a held output root");
        drop(held);
        waiting.join().unwrap()
    });
    waiting.unwrap();
}

#[test]
fn a_canceled_build_stops_waiting_for_an_output_root() {
    let (_directory, root, _held) = held_output_root();
    let handle = BuildCancelHandle::new();
    let result = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| lock_output_root(&handle, &root).map(|_| ()));
        std::thread::sleep(std::time::Duration::from_millis(150));
        handle.cancel();
        waiting.join().unwrap()
    });
    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
}

#[test]
fn an_unusable_output_root_is_reported_with_its_path() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let root = file.join("root");
    let Err(EditorProjectError::DotnetUnavailable(message)) = lock_output_root(&BuildCancelHandle::new(), &root) else {
        panic!("a root below a file was locked");
    };
    assert!(message.contains(&root.display().to_string()), "{message}");
}

#[test]
fn a_non_cancel_process_lock_failure_maps_to_dotnet_unavailable() {
    let failure = acacia_process_supervisor::ProcessRunError::cleanup_failure("wait for lock", "flock failed");
    let err = crate::project::build::map_output_lock_error(acacia_scripting_build::DotnetOutputError::Process(failure));
    assert!(
        matches!(err, EditorProjectError::DotnetUnavailable(ref message) if message.contains("wait for lock")),
        "expected DotnetUnavailable, got {err:?}"
    );
}

#[test]
fn the_editor_engine_build_writes_where_every_build_of_those_settings_does() {
    let manifest = ProjectManifest::from_toml(
        "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let packages = managed_packages_for_manifest(&manifest).unwrap();
    let defines = acacia_engine_packages::managed_engine_package_defines(&packages);
    let settings = acacia_scripting_build::EngineBuildSettings {
        package_defines: &defines,
        ..acacia_scripting_build::WHOLE_ENGINE
    };
    let workspace = acacia_paths::engine_source_root();
    let output = acacia_paths::engine_output_root(&workspace).unwrap();
    let root = settings.output_root(&output);
    assert!(root.starts_with(workspace.join("target/dotnet/filtered")));

    let engine_dll = ensure_editor_engine_dll(&BuildCancelHandle::new(), &workspace, &output, Some(&defines)).unwrap();

    assert_eq!(engine_dll, root.join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll"));
    let bytes = std::fs::read(&engine_dll).unwrap();
    let compiled = |name: &str| bytes.windows(name.len()).any(|window| window == name.as_bytes());
    assert!(compiled("ReloadBridge"), "the editor engine lacks the editor-only code");
    assert!(compiled("TweenClip"), "the editor engine lacks its package");

    let whole = ensure_editor_engine_dll(&BuildCancelHandle::new(), &workspace, &output, None).unwrap();
    assert_eq!(
        whole,
        workspace.join("target/dotnet/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll")
    );
}

#[test]
fn a_built_weaver_runs_under_the_lock_of_the_root_it_lies_in() {
    let directory = tempfile::tempdir().unwrap();
    let file = |name: &str, content: &str| {
        let path = directory.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    };
    let assembly = file("Game.dll", "not an assembly");
    let list = file("assemblies.txt", &assembly.display().to_string());
    let tools = acacia_project::scaffold::EnginePaths {
        engine_dll: directory.path().join("Acacia.Engine.dll"),
        source_generator_dll: None,
        weaver_dll: Some(file("Acacia.Weaver.dll", "not an assembly")),
        editor_dll: None,
    };
    let extract = |root: Option<&Path>| {
        crate::project::build::run_script_metadata_extraction(
            &file("Game.csproj", "<Project />"),
            directory.path(),
            &list,
            &tools,
            root,
            &BuildCancelHandle::new(),
        )
        .unwrap_err()
    };

    let root = assembly.join("root");
    let error = extract(Some(&root));
    let EditorProjectError::DotnetUnavailable(message) = &error else {
        panic!("a weaver ran without the lock of its root: {error}");
    };
    assert!(message.contains(&root.display().to_string()), "{message}");

    let error = extract(None);
    assert!(matches!(error, EditorProjectError::ScriptMetadataFailed(_)), "{error}");
}
