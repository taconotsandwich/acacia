fn editor_engine_dir(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    std::fs::write(
        path.join("Acacia.Engine.dll"),
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();
    path.to_path_buf()
}

fn tool_file(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"tool").unwrap();
    path.to_path_buf()
}

/// A checkout's whole-engine build with an editor engine, source generator
/// and weaver.
fn whole_engine_build(root: &Path) -> PathBuf {
    editor_engine_dir(&root.join("bin/Acacia.Engine/Debug/net10.0"));
    tool_file(&root.join("bin/Acacia.SourceGenerator/Release/netstandard2.0/Acacia.SourceGenerator.dll"));
    tool_file(&root.join("bin/Acacia.Weaver/Release/net10.0/Acacia.Weaver.dll"));
    root.to_path_buf()
}

#[test]
fn an_install_uses_only_the_assemblies_it_ships() {
    let temp = tempfile::tempdir().unwrap();
    let whole = whole_engine_build(&temp.path().join("target/dotnet"));
    let bundled = editor_engine_dir(&temp.path().join("tree/lib/dotnet"));
    let source_generator_dll = tool_file(&bundled.join("Acacia.SourceGenerator.dll"));
    let weaver_dll = tool_file(&bundled.join("Acacia.Weaver.dll"));
    let editor_dll = tool_file(&bundled.join("Acacia.Editor.dll"));

    let source = acacia_paths::ManagedToolSource::Install(bundled.clone());
    let tools = resolve_editor_dotnet_tools(&source, Some(&whole), None).unwrap();

    assert_eq!(tools.engine_dll, bundled.join("Acacia.Engine.dll"));
    assert_eq!(tools.source_generator_dll, Some(source_generator_dll));
    assert_eq!(tools.weaver_dll, Some(weaver_dll));
    assert_eq!(tools.editor_dll, Some(editor_dll));
}

#[test]
fn an_install_without_its_engine_never_falls_back_to_the_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let whole = whole_engine_build(&temp.path().join("target/dotnet"));
    let bundled = temp.path().join("tree/lib/dotnet");
    std::fs::create_dir_all(&bundled).unwrap();

    let source = acacia_paths::ManagedToolSource::Install(bundled.clone());
    let Err(error) = resolve_editor_dotnet_tools(&source, Some(&whole), None) else {
        panic!("an install without its engine resolved");
    };

    assert!(
        matches!(&error, EditorProjectError::BundledEngineMissing(dir) if *dir == bundled.display().to_string()),
        "{error:?}"
    );
}

#[test]
fn the_engine_dir_is_the_only_directory_read() {
    let temp = tempfile::tempdir().unwrap();
    let whole = whole_engine_build(&temp.path().join("target/dotnet"));
    let engine_dir = editor_engine_dir(&temp.path().join("engine"));
    let editor_dir = temp.path().join("editor");
    tool_file(&editor_dir.join("Acacia.Editor.dll"));

    let source = acacia_paths::ManagedToolSource::EngineDir(engine_dir.clone());
    let tools = resolve_editor_dotnet_tools(&source, Some(&whole), Some(&editor_dir)).unwrap();

    assert_eq!(tools.engine_dll, engine_dir.join("Acacia.Engine.dll"));
    assert_eq!(tools.source_generator_dll, None);
    assert_eq!(tools.weaver_dll, None);

    let empty = temp.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let source = acacia_paths::ManagedToolSource::EngineDir(empty.clone());
    let Err(error) = resolve_editor_dotnet_tools(&source, Some(&whole), None) else {
        panic!("an engine dir without its engine resolved");
    };
    assert!(
        matches!(&error, EditorProjectError::EngineDirMissingEngine(dir) if *dir == empty.display().to_string()),
        "{error:?}"
    );
}

#[test]
fn a_checkout_uses_its_whole_engine_build_and_the_editor_assembly_it_loads() {
    let temp = tempfile::tempdir().unwrap();
    let whole = whole_engine_build(&temp.path().join("target/dotnet"));
    let editor_dir = temp.path().join("editor");
    let editor_dll = tool_file(&editor_dir.join("Acacia.Editor.dll"));

    let checkout = acacia_paths::ManagedToolSource::Checkout;
    let tools = resolve_editor_dotnet_tools(&checkout, Some(&whole), Some(&editor_dir)).unwrap();

    assert_eq!(
        tools.engine_dll,
        whole.join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll")
    );
    assert_eq!(
        tools.source_generator_dll,
        Some(whole.join("bin/Acacia.SourceGenerator/Release/netstandard2.0/Acacia.SourceGenerator.dll"))
    );
    assert_eq!(
        tools.weaver_dll,
        Some(whole.join("bin/Acacia.Weaver/Release/net10.0/Acacia.Weaver.dll"))
    );
    assert_eq!(tools.editor_dll, Some(editor_dll));

    let unbuilt = temp.path().join("unbuilt");
    assert!(matches!(
        resolve_editor_dotnet_tools(&checkout, Some(&unbuilt), Some(&editor_dir)),
        Err(EditorProjectError::EnginePathsUnavailable)
    ));
}

#[test]
fn an_engine_without_the_editor_bridge_is_never_used() {
    let temp = tempfile::tempdir().unwrap();
    let bundled = temp.path().join("tree/lib/dotnet");
    std::fs::create_dir_all(&bundled).unwrap();
    std::fs::write(
        bundled.join("Acacia.Engine.dll"),
        managed_engine_test_fixture::managed_pe_fixture(
            "Acacia.Engine",
            Some(("Acacia.Engine", "RuntimeBridge")),
        ),
    )
    .unwrap();

    assert!(matches!(
        resolve_editor_dotnet_tools(&acacia_paths::ManagedToolSource::Install(bundled), None, None),
        Err(EditorProjectError::BundledEngineMissing(_))
    ));
}

#[test]
fn only_a_checkout_builds_the_editors_managed_tools() {
    let temp = tempfile::tempdir().unwrap();
    let bundled = editor_engine_dir(&temp.path().join("tree/lib/dotnet"));
    let canceled = BuildCancelHandle::new();
    canceled.cancel();

    let tools = prepare_editor_dotnet_tools(&acacia_paths::ManagedToolSource::Install(bundled.clone()), "", &canceled)
        .expect("an install's prebuilt tools run no dotnet build");
    assert_eq!(tools.engine_dll, bundled.join("Acacia.Engine.dll"));

    assert!(matches!(
        prepare_editor_dotnet_tools(&acacia_paths::ManagedToolSource::Checkout, "", &canceled),
        Err(EditorProjectError::BuildCancelled)
    ));
}

#[test]
fn the_editor_script_build_sets_acacia_editor() {
    let args = editor_script_build_args(
        Path::new("/project/Game.csproj"),
        Path::new("/project/out"),
        Path::new("/engine/Acacia.Engine.dll"),
        Some(Path::new("/engine/Acacia.Editor.dll")),
        "",
        &[PathBuf::from("/packages/PixelFx/PixelFx.csproj")],
        Path::new("/project/assemblies.txt"),
    );

    assert!(args.iter().any(|arg| arg == "-p:AcaciaEditor=true"));
    assert!(
        args.iter()
            .any(|arg| arg == msbuild_property_arg("AcaciaEngineAssembly", "/engine/Acacia.Engine.dll").as_str())
    );
    assert!(
        args.iter()
            .any(|arg| arg == msbuild_property_arg("AcaciaEditorAssembly", "/engine/Acacia.Editor.dll").as_str())
    );
    assert!(
        args.iter()
            .any(|arg| arg == msbuild_property_arg("AcaciaEntryProject", "/project/Game.csproj").as_str())
    );
    assert!(
        args.iter().any(|arg| {
            arg == msbuild_property_arg(
                "AcaciaPackageScriptProjects",
                "/packages/PixelFx/PixelFx.csproj",
            )
            .as_str()
        })
    );
    assert!(!args.iter().any(|arg| arg.to_string_lossy().contains("DirectoryBuildPropsPath")));
}

#[test]
fn script_metadata_extraction_requires_the_behavior_task_manifest() {
    let temp = tempfile::tempdir().unwrap();
    for artifact in [
        "script_fields.rs",
        "field_map.bin",
        "behavior_manifest.json",
        "data_manifest.json",
        "descriptor_manifest.json",
    ] {
        std::fs::write(temp.path().join(artifact), b"{}").unwrap();
    }

    let missing = require_script_metadata_artifacts(temp.path())
        .expect_err("a palette source the weaver left out must fail the build");
    assert!(
        missing.to_string().contains("behavior_task_manifest.json"),
        "{missing}"
    );

    std::fs::write(temp.path().join("behavior_task_manifest.json"), b"{}").unwrap();
    require_script_metadata_artifacts(temp.path()).expect("every artifact is present");
}
