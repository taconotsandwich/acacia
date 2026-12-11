#[test]
fn editor_dotnet_tools_resolve_bundled_tools_without_workspace_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dll = temp.path().join("Acacia.Engine.dll");
    let source_generator_dll = temp.path().join("Acacia.SourceGenerator.dll");
    let weaver_dll = temp.path().join("Acacia.Weaver.dll");
    let editor_dll = temp.path().join("Acacia.Editor.dll");
    std::fs::write(
        &engine_dll,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();
    std::fs::write(&source_generator_dll, b"source-generator").unwrap();
    std::fs::write(&weaver_dll, b"weaver").unwrap();
    std::fs::write(&editor_dll, b"editor").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::AppBundle,
        &[temp.path().to_path_buf()],
    )
    .expect("bundled tool directory should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::AppBundle);
    assert!(!tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert_eq!(
        tools.engine_paths.source_generator_dll.as_deref(),
        Some(source_generator_dll.as_path())
    );
    assert_eq!(
        tools.engine_paths.weaver_dll.as_deref(),
        Some(weaver_dll.as_path())
    );
    assert_eq!(
        tools.engine_paths.editor_dll.as_deref(),
        Some(editor_dll.as_path())
    );
}

fn editor_engine_dir(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    std::fs::write(
        path.join("Acacia.Engine.dll"),
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();
    path.to_path_buf()
}

#[test]
fn a_bundled_editor_uses_only_the_assemblies_its_bundle_ships() {
    let temp = tempfile::tempdir().unwrap();
    let bundled = editor_engine_dir(&temp.path().join("bundle/lib/dotnet"));
    let workspace = editor_engine_dir(&temp.path().join("workspace"));

    let tools = resolve_editor_dotnet_tools_in(None, Some(bundled.clone()), &[workspace], None)
        .expect("the bundle's own engine should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::AppBundle);
    assert_eq!(
        tools.engine_paths.engine_dll,
        bundled.join("Acacia.Engine.dll")
    );
}

#[test]
fn a_bundle_without_its_engine_never_falls_back_to_the_workspace() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = editor_engine_dir(&temp.path().join("workspace"));

    assert!(
        resolve_editor_dotnet_tools_in(
            None,
            Some(temp.path().join("bundle/lib/dotnet")),
            &[workspace],
            None
        )
        .is_none()
    );
}

#[test]
fn a_cargo_built_editor_uses_the_workspace_output() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = editor_engine_dir(&temp.path().join("workspace"));

    let tools = resolve_editor_dotnet_tools_in(None, None, &[workspace], None)
        .expect("the workspace engine should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::Workspace);
}

#[test]
fn a_cargo_built_editor_references_the_editor_assembly_it_loads() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = editor_engine_dir(&temp.path().join("workspace"));
    let editor_dir = editor_engine_dir(&temp.path().join("editor"));
    std::fs::write(editor_dir.join("Acacia.Editor.dll"), b"editor").unwrap();

    let tools = resolve_editor_dotnet_tools_in(
        None,
        None,
        std::slice::from_ref(&workspace),
        Some(&editor_dir),
    )
    .expect("the workspace engine should resolve");

    assert_eq!(
        tools.engine_paths.engine_dll,
        workspace.join("Acacia.Engine.dll")
    );
    assert_eq!(
        tools.engine_paths.editor_dll,
        Some(editor_dir.join("Acacia.Editor.dll"))
    );
}

#[test]
fn editor_dotnet_tools_workspace_source_allows_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dll = temp.path().join("Acacia.Engine.dll");
    std::fs::write(
        &engine_dll,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::Workspace,
        &[temp.path().to_path_buf()],
    )
    .expect("workspace engine DLL should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::Workspace);
    assert!(tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert!(tools.engine_paths.source_generator_dll.is_none());
    assert!(tools.engine_paths.weaver_dll.is_none());
}

#[test]
fn editor_dotnet_tools_explicit_engine_can_use_separate_generator_candidate() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dir = temp.path().join("engine");
    let generator_dir = temp.path().join("generator");
    let weaver_dir = temp.path().join("weaver");
    std::fs::create_dir_all(&engine_dir).unwrap();
    std::fs::create_dir_all(&generator_dir).unwrap();
    std::fs::create_dir_all(&weaver_dir).unwrap();

    let engine_dll = engine_dir.join("Acacia.Engine.dll");
    let source_generator_dll = generator_dir.join("Acacia.SourceGenerator.dll");
    let weaver_dll = weaver_dir.join("Acacia.Weaver.dll");
    std::fs::write(
        &engine_dll,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();
    std::fs::write(&source_generator_dll, b"source-generator").unwrap();
    std::fs::write(&weaver_dll, b"weaver").unwrap();
    // An editor assembly away from the engine was built against another one.
    std::fs::write(generator_dir.join("Acacia.Editor.dll"), b"editor").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::ExplicitEngineDir,
        &[engine_dir, generator_dir, weaver_dir],
    )
    .expect("explicit engine with separate tool dirs should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::ExplicitEngineDir);
    assert!(!tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert_eq!(
        tools.engine_paths.source_generator_dll.as_deref(),
        Some(source_generator_dll.as_path())
    );
    assert_eq!(
        tools.engine_paths.weaver_dll.as_deref(),
        Some(weaver_dll.as_path())
    );
    assert!(tools.engine_paths.editor_dll.is_none());
}

#[test]
fn editor_dotnet_tools_skip_managed_engine_without_reload_bridge() {
    let temp = tempfile::tempdir().unwrap();
    let poisoned_dir = temp.path().join("poisoned");
    let editor_dir = temp.path().join("editor");
    std::fs::create_dir_all(&poisoned_dir).unwrap();
    std::fs::create_dir_all(&editor_dir).unwrap();
    std::fs::write(
        poisoned_dir.join("Acacia.Engine.dll"),
        managed_engine_test_fixture::managed_pe_fixture(
            "Acacia.Engine",
            Some(("Acacia.Engine", "RuntimeBridge")),
        ),
    )
    .unwrap();
    let editor_engine = editor_dir.join("Acacia.Engine.dll");
    std::fs::write(
        &editor_engine,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::Workspace,
        &[poisoned_dir, editor_dir],
    )
    .expect("the editor-flavored candidate should resolve");

    assert_eq!(tools.engine_paths.engine_dll, editor_engine);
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
