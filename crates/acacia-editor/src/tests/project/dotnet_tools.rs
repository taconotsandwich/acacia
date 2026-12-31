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

/// The engine output root of a source that must not build, which never asks
/// for one.
fn no_engine_output_root() -> Result<PathBuf, EditorProjectError> {
    panic!("a prebuilt engine asked for the engine output root")
}

#[test]
fn an_engine_dir_builds_nothing_and_every_other_source_builds_the_projects_engine() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dir = editor_engine_dir(&temp.path().join("engine"));
    let bundled = editor_engine_dir(&temp.path().join("tree/lib/dotnet"));
    let workspace = acacia_paths::engine_source_root();
    let canceled = BuildCancelHandle::new();
    canceled.cancel();

    let tools = prepare_editor_dotnet_tools(
        &acacia_paths::ManagedToolSource::EngineDir(engine_dir.clone()),
        &workspace,
        no_engine_output_root,
        "",
        &canceled,
        |stage: &str| panic!("an engine dir reported the build stage {stage}"),
    )
    .expect("an engine dir runs no dotnet build");
    assert_eq!(tools.engine_dll, engine_dir.join("Acacia.Engine.dll"));

    for source in [
        acacia_paths::ManagedToolSource::Install(bundled),
        acacia_paths::ManagedToolSource::Checkout,
    ] {
        let cache = || Ok(temp.path().join("cache"));
        let mut stages = Vec::new();
        let stage = |stage: &str| stages.push(stage.to_owned());
        let prepared = prepare_editor_dotnet_tools(&source, &workspace, cache, "", &canceled, stage);
        assert!(
            matches!(prepared, Err(EditorProjectError::BuildCancelled)),
            "{source:?} compiled no engine for the project: {:?}",
            prepared.map(|tools| tools.engine_dll)
        );
        assert_eq!(stages, [ENGINE_BUILD_STAGE], "{source:?} reported no engine build stage");
    }
}

/// An install under `prefix`. Its engine snapshot holds the engine-build
/// stamp, the repository's MSBuild props and SDK pin, and an `Acacia.Engine`
/// project small enough to build in a test, which compiles `TweeningMarker`
/// only with the define of `acacia-tweening`. Its managed directory holds an
/// editor engine, the editor assembly, the source generator and the weaver.
fn fake_install(prefix: &Path) -> (PathBuf, PathBuf) {
    let bundle = acacia_paths::install::Bundle::prefix(prefix.to_path_buf());
    let snapshot = bundle.engine_source_dir();
    let engine = snapshot.join("dotnet/Acacia/Engine");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(snapshot.join(acacia_paths::install::INSTALL_IDENTITY_FILE), b"{}").unwrap();
    let checkout = acacia_paths::engine_source_root();
    for file in ["Directory.Build.props", "global.json"] {
        std::fs::copy(checkout.join(file), snapshot.join(file)).unwrap();
    }
    std::fs::write(
        engine.join("Acacia.Engine.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n    \
         <AcaciaNamingAnalyzers>false</AcaciaNamingAnalyzers>\n    \
         <DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>\n  \
         </PropertyGroup>\n</Project>\n",
    )
    .unwrap();
    std::fs::write(
        engine.join("Engine.cs"),
        "namespace Acacia;\npublic static class EngineMarker { }\n#if ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING\n\
         public static class TweeningMarker { }\n#endif\n",
    )
    .unwrap();
    let dotnet = editor_engine_dir(&bundle.dotnet_dir());
    for tool in ["Acacia.Editor.dll", "Acacia.SourceGenerator.dll", "Acacia.Weaver.dll"] {
        tool_file(&dotnet.join(tool));
    }
    (snapshot, dotnet)
}

/// Every file under `dir`, relative to it, sorted.
fn file_inventory(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, files);
            } else {
                files.push(path.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    files
}

/// The managed package defines of a project that enables `enabled`.
fn package_defines_of(enabled: &str) -> String {
    let manifest = ProjectManifest::from_toml(&format!(
        "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"{enabled}\"]\n"
    ))
    .unwrap();
    acacia_engine_packages::managed_engine_package_defines(&managed_packages_for_manifest(&manifest).unwrap())
}

fn compiles(assembly: &Path, type_name: &str) -> bool {
    std::fs::read(assembly)
        .unwrap()
        .windows(type_name.len())
        .any(|window| window == type_name.as_bytes())
}

#[test]
fn an_installed_editor_builds_its_projects_engine_in_the_cache_and_never_in_its_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let (snapshot, bundled) = fake_install(&temp.path().join("tree"));
    let cache = temp.path().join("cache/engine/snapshot");
    let snapshot_files = file_inventory(&snapshot);
    let defines = package_defines_of("acacia-tweening");
    let root = acacia_scripting_build::EngineBuildSettings {
        package_defines: &defines,
        ..acacia_scripting_build::WHOLE_ENGINE
    }
    .output_root(&cache);
    let engine_dll = root.join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll");
    let mut stages = Vec::new();

    let tools = prepare_editor_dotnet_tools(
        &acacia_paths::ManagedToolSource::Install(bundled.clone()),
        &snapshot,
        || Ok(cache.clone()),
        &defines,
        &BuildCancelHandle::new(),
        |stage: &str| stages.push((stage.to_owned(), engine_dll.exists())),
    )
    .unwrap();

    assert_eq!(
        stages,
        [(ENGINE_BUILD_STAGE.to_owned(), false)],
        "the engine build did not report its stage before it started"
    );
    assert!(root.starts_with(cache.join("dotnet/filtered")), "{}", root.display());
    assert_eq!(tools.engine_dll, engine_dll);
    assert!(
        compiles(&tools.engine_dll, "TweeningMarker"),
        "the editor engine lacks the project's package"
    );
    assert_eq!(tools.editor_dll, Some(bundled.join("Acacia.Editor.dll")));
    assert_eq!(
        tools.source_generator_dll,
        Some(bundled.join("Acacia.SourceGenerator.dll"))
    );
    assert_eq!(tools.weaver_dll, Some(bundled.join("Acacia.Weaver.dll")));
    assert!(
        !cache.join("dotnet/bin").exists(),
        "an installed editor built the whole engine or a managed tool"
    );
    assert_eq!(
        file_inventory(&snapshot),
        snapshot_files,
        "an installed editor wrote into its engine snapshot"
    );
}

#[test]
fn each_package_set_gets_its_own_installed_editor_engine_and_a_repeat_reuses_it() {
    let temp = tempfile::tempdir().unwrap();
    let (snapshot, bundled) = fake_install(&temp.path().join("tree"));
    let cache = temp.path().join("cache/engine/snapshot");
    let build = |enabled: &str| {
        prepare_editor_dotnet_tools(
            &acacia_paths::ManagedToolSource::Install(bundled.clone()),
            &snapshot,
            || Ok(cache.clone()),
            &package_defines_of(enabled),
            &BuildCancelHandle::new(),
            |_: &str| {},
        )
        .unwrap()
        .engine_dll
    };

    let tweening = build("acacia-tweening");
    let input = build("acacia-input");
    let tweening_again = build("acacia-tweening");

    assert_ne!(tweening, input);
    assert_eq!(tweening_again, tweening);
    assert_eq!(
        std::fs::read_dir(cache.join("dotnet/filtered")).unwrap().count(),
        2,
        "two package sets did not build into two folders"
    );
    assert!(compiles(&tweening, "TweeningMarker"));
    assert!(!compiles(&input, "TweeningMarker"));
}

/// The arguments the script build of `role` gives `dotnet`, with the editor's
/// assembly at `editor_dll`.
fn script_build_args(role: RuntimeRole, editor_dll: Option<&str>) -> Vec<String> {
    let tools = acacia_project::scaffold::EnginePaths {
        engine_dll: PathBuf::from("/engine/Acacia.Engine.dll"),
        source_generator_dll: None,
        weaver_dll: None,
        editor_dll: editor_dll.map(PathBuf::from),
    };
    editor_script_build_args(
        role,
        Path::new("/project/Game.csproj"),
        Path::new("/project/out"),
        &tools,
        "",
        &[PathBuf::from("/packages/PixelFx/PixelFx.csproj")],
        Path::new("/project/assemblies.txt"),
    )
    .into_iter()
    .map(|arg| arg.into_string().unwrap())
    .collect()
}

#[test]
fn a_script_build_names_its_engine_its_project_and_its_packages() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let args = script_build_args(role, None);
        for (property, value) in [
            ("AcaciaEngineAssembly", "/engine/Acacia.Engine.dll"),
            ("AcaciaEntryProject", "/project/Game.csproj"),
            ("AcaciaPackageScriptProjects", "/packages/PixelFx/PixelFx.csproj"),
            ("AcaciaMetadataAssemblyList", "/project/assemblies.txt"),
        ] {
            assert!(args.contains(&msbuild_property_arg(property, value)), "{role:?}: {property}");
        }
        assert!(!args.iter().any(|arg| arg.contains("DirectoryBuildPropsPath")));
    }
}

#[test]
fn only_a_clients_scripts_are_compiled_for_the_editor() {
    let editor_args = |role, editor_dll| {
        let mut args = script_build_args(role, editor_dll);
        args.retain(|arg| arg.starts_with("-p:AcaciaEditor"));
        args
    };
    let editor_dll = "/engine/Acacia.Editor.dll";

    assert_eq!(
        editor_args(RuntimeRole::Client, Some(editor_dll)),
        [
            "-p:AcaciaEditor=true".to_owned(),
            msbuild_property_arg("AcaciaEditorAssembly", editor_dll),
        ]
    );
    assert_eq!(editor_args(RuntimeRole::Client, None), ["-p:AcaciaEditor=true"]);
    assert!(editor_args(RuntimeRole::Server, Some(editor_dll)).is_empty());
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

#[test]
fn the_script_build_reports_its_engine_build_as_a_stage_before_the_build_starts() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("staged");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("staged.acaprj"),
        "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let cancel = BuildCancelHandle::new();
    let mut stages = Vec::new();

    // Canceling on the first stage stops the build before its first dotnet
    // run, so the stage came before any engine build.
    let params = BuildScriptsParams {
        project_dir,
        role: RuntimeRole::Client,
    };
    let result = run_build_scripts_blocking(&params, &cancel, |progress| {
        let ScriptBuildProgress::Stage(stage) = progress else {
            panic!("the build warned before its engine stage: {progress:?}");
        };
        stages.push(stage.to_owned());
        cancel.cancel();
    });

    assert!(
        matches!(result, Err(EditorProjectError::BuildCancelled)),
        "the build went on past its canceled engine stage: {:?}",
        result.map(|outcome| outcome.info_message)
    );
    assert_eq!(stages, [ENGINE_BUILD_STAGE]);
}
