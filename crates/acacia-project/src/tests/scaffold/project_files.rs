use super::*;

fn create_package_project(project: &Path, name: &str, packages: &[&str]) {
    create_project_with_packages(
        project,
        name,
        PackageScaffoldOptions {
            engine_packages: packages
                .iter()
                .map(|package| (*package).to_string())
                .collect(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn scaffolded_registry_declares_node_type_names() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("typed-registry");

    create_project(&project, "typed-registry", ScaffoldOptions::default()).unwrap();

    let registry = project_registry_toml(&project);
    let mut checked = 0;
    for entry in registry.split("[[assets]]").skip(1) {
        let path_line = entry
            .lines()
            .find(|l| l.trim_start().starts_with("path = "))
            .unwrap();
        let path = path_line.split('"').nth(1).unwrap();
        if !path.ends_with(".acacia") {
            continue;
        }
        assert!(
            entry.contains("type_name = \"acacia.node.nodeasset\""),
            "registry entry for {path} missing type_name=\"acacia.node.nodeasset\":\n{entry}"
        );
        checked += 1;
    }
    assert!(checked > 0, "expected at least one .acacia registry entry");
}

#[test]
fn default_template_copies_only_the_3d_minimal_project() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("test-project");

    create_project(&project_path, "test-project", ScaffoldOptions::default()).unwrap();

    assert!(project_path.join("acacia.toml").exists());
    let store = open_project_import_store(&project_path);
    let generation = store
        .generation_sha256()
        .expect("scaffolded store has an active generation");
    assert!(project_path
        .join("imports/generations")
        .join(generation.as_str())
        .join("registry.toml")
        .is_file());
    assert!(project_path.join(".gitattributes").exists());
    assert!(project_path.join(".gitconfig").exists());
    assert!(project_path.join(".gitignore").exists());
    assert!(project_path.join("hooks/pre-commit").exists());
    assert!(project_path.join("assets/worlds/main.acacia").exists());
    assert!(!project_path.join("assets/rendering").exists());
    assert!(!project_path
        .join("settings/project/render_pipeline.acaciadata")
        .exists());
    assert!(acacia_paths::project_cache_dir(&project_path).exists());
    let attributes = std::fs::read_to_string(project_path.join(".gitattributes")).unwrap();
    for rule in [
        "imports/assets.registry text eol=lf",
        "imports/generations/** text eol=lf",
    ] {
        assert!(
            attributes.lines().any(|line| line == rule),
            "scaffold must preserve canonical project-import bytes with '{rule}'"
        );
    }
    let ignore = std::fs::read_to_string(project_path.join(".gitignore")).unwrap();
    assert!(
        ignore.lines().any(|line| line == "/.acacia/"),
        "scaffold must ignore the one tree every import byproduct lands in"
    );
    assert!(
        !ignore.lines().any(|line| line.contains("imports")),
        "the tracked import baseline must stay committable in full"
    );
    assert!(!project_path.join("assets/materials").exists());
    assert!(!project_path.join("assets/scripts").exists());
    assert!(!project_path.join("settings/player").exists());
}

#[test]
fn registry_paths_are_project_relative() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("registry-test");

    create_project(&project_path, "registry-test", ScaffoldOptions::default()).unwrap();

    let registry = project_registry_toml(&project_path);
    let parsed: toml::Table = toml::from_str(&registry).unwrap();
    let assets = parsed["assets"].as_array().unwrap();
    assert!(!assets.is_empty());
    for asset in assets {
        let path = asset["path"].as_str().unwrap();
        assert!(
            path.starts_with("assets/"),
            "registry path '{path}' must be project-relative"
        );
    }

}

#[test]
fn package_driven_registry_uses_the_strict_v1_shape() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-registry");
    create_package_project(&project_path, "package-registry", &["acacia-rendering3d"]);

    let registry = project_registry_toml(&project_path);
    let parsed: toml::Table = toml::from_str(&registry).unwrap();
    assert_eq!(
        parsed["schema"].as_integer(),
        Some(i64::from(acacia_asset::REGISTRY_SCHEMA))
    );
    let assets = parsed["assets"].as_array().unwrap();
    assert!(!assets.is_empty());
    for asset in assets {
        let path = asset["path"].as_str().unwrap();
        assert!(path.starts_with("assets/"));
        assert_eq!(
            asset["key"].as_str(),
            Some(format!("project://{path}").as_str())
        );
        assert!(asset["type_name"]
            .as_str()
            .is_some_and(|type_name| !type_name.is_empty()));
    }
}

#[test]
fn generated_project_audio_buses_match_default_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("audio-bus-test");

    create_package_project(
        &project_path,
        "audio-bus-test",
        &["acacia-rendering3d", "acacia-audio", "acacia-script-cs"],
    );

    let content =
        std::fs::read_to_string(project_path.join("assets/scripts/ProjectAudioBuses.g.cs"))
            .unwrap();
    assert!(content.contains("namespace AudioBusTest.Scripts;"));
    assert!(content.contains("public static class ProjectAudioBuses"));
    assert!(content.contains("public static AudioBusId Music => new(1u);"));
    assert!(content.contains("public static AudioBus SfxBus => AudioMixer.GetBus(Sfx);"));
}

#[test]
fn manifest_is_parseable() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("parse-test");

    create_project(&project_path, "parse-test", ScaffoldOptions::default()).unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    let startup = manifest
        .build
        .startup_world
        .as_deref()
        .expect("scaffold must write [build].startup_world");
    assert_eq!(startup, "assets/worlds/main.acacia");

    // The consumer's startup key resolves to the node file the scaffold
    // actually emitted: the scaffolded value is honored, not ignored.
    assert!(
        project_path.join(startup).is_file(),
        "[build].startup_world must point at a node file the scaffold wrote"
    );
}

#[test]
fn scaffold_build_section_only_writes_consumed_keys() {
    // Regression: the scaffold used to emit `[build].targets` and
    // `[build].aot`, but `acacia build` derives target and AOT from CLI
    // flags and never reads those keys. Scaffolding them advertised
    // configuration the engine silently ignores. The only `[build]` key
    // the engine consumes is `startup_world`, so that is the only one the
    // scaffold writes.
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("build-keys");

    create_project(
        &project_path,
        "build-keys",
        ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = std::fs::read_to_string(project_path.join("acacia.toml")).unwrap();
    assert!(
        manifest.contains("startup_world = \"assets/worlds/main.acacia\""),
        "scaffold must keep the consumed [build].startup_world key"
    );
    assert!(
        !manifest.contains("targets ="),
        "scaffold must not write the ignored [build].targets key"
    );
    assert!(
        !manifest.contains("aot ="),
        "scaffold must not write the ignored [build].aot key"
    );
}

#[test]
fn world_file_is_valid_toml() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("toml-test");

    create_project(&project_path, "toml-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
    let parsed: Result<toml::Value, _> = toml::from_str(&content);
    assert!(parsed.is_ok());
}

#[test]
fn existing_dir_without_force_fails() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("existing");
    std::fs::create_dir_all(&project_path).unwrap();

    let result = create_project(&project_path, "existing", ScaffoldOptions::default());
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("--force"));
}

#[test]
fn force_flag_allows_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("force-test");
    std::fs::create_dir_all(&project_path).unwrap();

    let result = create_project(
        &project_path,
        "force-test",
        ScaffoldOptions {
            force: true,
            ..Default::default()
        },
    );
    assert!(result.is_ok());
    assert!(project_path.join("acacia.toml").exists());
}

#[test]
#[cfg(unix)]
fn pre_commit_is_executable() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("perm-test");

    create_project(&project_path, "perm-test", ScaffoldOptions::default()).unwrap();

    let metadata = std::fs::metadata(project_path.join("hooks/pre-commit")).unwrap();
    let mode = metadata.permissions().mode();
    assert!(mode & 0o111 != 0, "pre-commit should be executable");
}

#[test]
fn pre_commit_validates_the_staged_node_without_using_the_merge_driver() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("hook-test");

    create_project(&project_path, "hook-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join("hooks/pre-commit")).unwrap();
    assert!(content.contains("git show \":$file\""));
    assert!(content.contains("acacia validate-node - --path-label \"$file\""));
    assert!(!content.contains("acacia merge-tool"));
}

#[test]
fn gitattributes_has_merge_driver() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("git-test");

    create_project(&project_path, "git-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join(".gitattributes")).unwrap();
    assert!(content.contains("*.acacia merge=acacia"));
}

#[test]
fn gitconfig_has_merge_driver() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("gitconfig-test");

    create_project(&project_path, "gitconfig-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join(".gitconfig")).unwrap();
    assert!(content.contains("acacia merge-tool %O %A %B %P"));
    assert!(content.contains("hooksPath = hooks"));
}

#[test]
fn default_scaffold_initializes_git_with_project_config() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("git-init-test");

    create_project(&project_path, "git-init-test", ScaffoldOptions::default()).unwrap();

    assert!(project_path.join(".git").is_dir());
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(&project_path)
        .args(["config", "--local", "--get", "include.path"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        "../.gitconfig"
    );
}

#[test]
fn git_initialization_reports_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let error = init_git_with_program(dir.path(), OsStr::new("acacia-test-missing-git-executable"))
        .unwrap_err();

    assert!(matches!(error, ProjectError::Io(_)));
}

#[test]
fn git_initialization_reports_failed_process() {
    let output = std::process::Command::new("git")
        .arg("acacia-test-invalid-subcommand")
        .output()
        .unwrap();
    let error = require_git_success("initialize", output).unwrap_err();

    assert!(matches!(
        error,
        ProjectError::Other(message)
            if message.starts_with("git failed to initialize project:")
    ));
}

#[test]
fn settings_files_have_type_field() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("settings-test");

    create_package_project(
        &project_path,
        "settings-test",
        &[
            "acacia-rendering3d",
            "acacia-physics3d",
            "acacia-input",
            "acacia-audio",
            "acacia-terrain3d",
        ],
    );

    let physics =
        std::fs::read_to_string(project_path.join("settings/project/physics.acaciadata")).unwrap();
    assert!(physics.starts_with("type = \"PhysicsSettings3D\""));

    let layers =
        std::fs::read_to_string(project_path.join("settings/project/layers.acaciadata")).unwrap();
    assert!(layers.starts_with("type = \"LayerSettings\""));

    // Scaffolds author no renderer: the plugin-assembled default pipeline is
    // the default, and renderer authoring is a deliberate editor act.
    assert!(!project_path
        .join("settings/project/render_pipeline.acaciadata")
        .exists());
    assert!(!project_path.join("assets/rendering").exists());
}

#[test]
fn explicit_csharp_package_creates_csharp_project() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("csharp-test");

    create_package_project(
        &project_path,
        "my-game",
        &["acacia-rendering3d", "acacia-script-cs"],
    );

    assert_eq!(
        std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap(),
        std::fs::read_to_string(
            sample_project_path("3d-minimal")
                .unwrap()
                .join("assets/worlds/main.acacia")
        )
        .unwrap(),
        "package selection must preserve the canonical 3D world"
    );

    assert!(project_path.join("assets/scripts/MyGame.csproj").exists());
    assert!(project_path
        .join("assets/scripts/SampleBehaviour.cs")
        .exists());

    let csproj =
        std::fs::read_to_string(project_path.join("assets/scripts/MyGame.csproj")).unwrap();
    assert!(csproj.contains("<RootNamespace>MyGame</RootNamespace>"));
    assert!(
        !csproj.contains("engine.props"),
        ".csproj should not reference engine.props"
    );

    let cs =
        std::fs::read_to_string(project_path.join("assets/scripts/SampleBehaviour.cs")).unwrap();
    assert!(cs.contains("namespace MyGame.Scripts;"));
    assert!(cs.contains("class SampleBehaviour"));
}

#[test]
fn generates_directory_build_props_when_paths_provided() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("props-test");

    let engine_dll = dir.path().join("Acacia.Engine.dll");
    let generator_dll = dir.path().join("Acacia.SourceGenerator.dll");
    let weaver_dll = dir.path().join("Acacia.Weaver.dll");
    std::fs::write(&engine_dll, b"fake-dll").unwrap();
    std::fs::write(&generator_dll, b"fake-analyzer").unwrap();
    std::fs::write(&weaver_dll, b"fake-weaver").unwrap();

    let paths = EnginePaths {
        engine_dll: engine_dll.clone(),
        source_generator_dll: Some(generator_dll.clone()),
        weaver_dll: Some(weaver_dll.clone()),
    };

    create_project_with_packages(
        &project_path,
        "props-test",
        PackageScaffoldOptions {
            engine_packages: vec![
                "acacia-rendering3d".to_string(),
                "acacia-script-cs".to_string(),
            ],
            skip_git_init: true,
            engine_paths: Some(&paths),
            ..Default::default()
        },
    )
    .unwrap();

    let props_path = project_path.join("Directory.Build.props");
    assert!(props_path.exists());
    let content = std::fs::read_to_string(&props_path).unwrap();
    assert!(content.contains("Auto-generated by Acacia"));
    assert!(content.contains(&engine_dll.to_string_lossy().to_string()));
    assert!(content.contains(&generator_dll.to_string_lossy().to_string()));
    assert!(content.contains(&format!(
        "<AdditionalFiles Include=\"{}\" />",
        project_path.join("assets/**/*.acaciadata").display()
    )));
    // The IL weave target is emitted when a weaver path is supplied, hooks
    // AfterTargets="Compile", and references the built weaver DLL.
    assert!(
        content.contains("Name=\"AcaciaWeaveAssembly\""),
        "Directory.Build.props must emit the weave target when a weaver is provided"
    );
    assert!(content.contains("AfterTargets=\"Compile\""));
    assert!(content.contains(&weaver_dll.to_string_lossy().to_string()));
    // The import-weave target is emitted alongside it: it retargets referenced
    // prebuilt game-library DLLs to weaved copies before the compiler and
    // copy-local staging consume them.
    assert!(
        content.contains("Name=\"AcaciaImportWeaveReferences\""),
        "Directory.Build.props must emit the import-weave target when a weaver is provided"
    );
    assert!(content.contains("AfterTargets=\"ResolveAssemblyReferences\""));
    assert!(content.contains("--import-references"));
    assert!(content.contains("--metadata-out"));
    let exec_nodes = content
        .split("<Exec")
        .skip(1)
        .map(|tail| tail.split_once("/>").expect("generated Exec must close").0)
        .collect::<Vec<_>>();
    assert_eq!(exec_nodes.len(), 2, "generated props must contain both Exec nodes");
    let resolver_target = content
        .split_once("<Target Name=\"AcaciaResolveDotNetHost\">")
        .expect("generated props must contain the dotnet-host resolver target")
        .1
        .split_once("</Target>")
        .expect("dotnet-host resolver target must close")
        .0;
    assert!(resolver_target.contains(
        "<AcaciaDotNetHostFileName>dotnet</AcaciaDotNetHostFileName>"
    ));
    assert!(resolver_target.contains(
        "<AcaciaDotNetHostFileName Condition=\"'$(OS)' == 'Windows_NT'\">dotnet.exe</AcaciaDotNetHostFileName>"
    ));
    assert!(resolver_target.contains(
        "<AcaciaDotNetHostPath Condition=\"'$(DOTNET_HOST_PATH)' != ''\">$(DOTNET_HOST_PATH)</AcaciaDotNetHostPath>"
    ));
    assert!(resolver_target.contains(
        "$([MSBuild]::NormalizePath('$(NetCoreRoot)', '$(AcaciaDotNetHostFileName)'))"
    ));
    assert_eq!(content.matches("DependsOnTargets=\"AcaciaResolveDotNetHost\"").count(), 2);
    assert!(exec_nodes.iter().all(|node| node.contains(
        "Command=\"&quot;$(AcaciaDotNetHostPath)&quot; &quot;"
    )));
    assert!(!content.contains("Command=\"dotnet"));
    assert!(!content.contains("'%(ReferencePath.HintPath)' != ''"));
    assert!(content.contains("Name=\"AcaciaWriteMetadataAssemblyList\""));
    assert!(content.contains("$(AcaciaMetadataAssemblyList)"));
    assert!(content.contains("<_AcaciaMetadataAssembly Include=\"$(TargetPath)\" />"));
    assert!(content.contains("ReferenceSourceTarget)' == 'ProjectReference"));
    assert!(content.contains("Filename)' != 'Acacia.Engine'"));
    assert!(content.contains("@(_AcaciaImportMetadata)"));
    assert!(content.contains(&format!(
        "Inputs=\"@(IntermediateAssembly);{}\"",
        weaver_dll.to_string_lossy()
    )));
    // The build-output redirect is emitted unconditionally now that the
    // engine is native-only.
    assert!(
        content.contains("<BaseOutputPath>"),
        "Directory.Build.props must redirect BaseOutputPath"
    );
    assert!(
        !content.contains("AcaciaBrowserWasm"),
        "native-only props must not reference AcaciaBrowserWasm"
    );
}

#[test]
fn rebuilt_weaver_invalidates_the_incremental_weave_marker() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("weaver-input-test");
    std::fs::create_dir_all(&project_path).unwrap();
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    let weaver_dll = dir.path().join("Acacia.Weaver.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();
    std::fs::write(&weaver_dll, b"weaver-v1").unwrap();
    let paths = EnginePaths {
        engine_dll,
        source_generator_dll: None,
        weaver_dll: Some(weaver_dll.clone()),
    };

    generate_directory_build_props(&project_path, &paths, "", None, &[]).unwrap();
    let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();

    assert!(content.contains(&format!(
        "Inputs=\"@(IntermediateAssembly);{}\"",
        weaver_dll.to_string_lossy()
    )));
    assert!(content.contains("Outputs=\"@(IntermediateAssembly-&gt;'%(FullPath).acaciaweaved')\""));
}

#[test]
fn managed_package_projects_are_modules_in_the_single_entry_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-reference-test");
    std::fs::create_dir_all(&project_path).unwrap();
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    let weaver_dll = dir.path().join("Acacia.Weaver.dll");
    let entry_csproj = project_path.join("Game.csproj");
    let package_csproj = dir.path().join("PackageScripts.csproj");
    for path in [&engine_dll, &weaver_dll, &entry_csproj, &package_csproj] {
        std::fs::write(path, b"fixture").unwrap();
    }
    let paths = EnginePaths {
        engine_dll,
        source_generator_dll: None,
        weaver_dll: Some(weaver_dll),
    };

    generate_directory_build_props(
        &project_path,
        &paths,
        "",
        Some(&entry_csproj),
        std::slice::from_ref(&package_csproj),
    )
    .unwrap();
    let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();

    assert!(content.contains(&format!(
        "<PropertyGroup Condition=\"'$(MSBuildProjectFullPath)' == '{}'\">",
        entry_csproj.canonicalize().unwrap().display()
    )));
    assert!(content.contains("<ItemGroup Condition=\"'$(AcaciaEntryAssembly)' == 'true'\">"));
    assert!(content.contains(&format!(
        "<ProjectReference Include=\"{}\" />",
        package_csproj.display()
    )));
    assert!(content.contains("<_AcaciaMetadataAssembly Include=\"$(TargetPath)\" />"));
    assert!(content.contains("ReferenceSourceTarget)' == 'ProjectReference"));
    assert!(content.contains("Filename)' != 'Acacia.Engine'"));
}

#[test]
fn creates_sln_file() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("sln-test");
    create_package_project(
        &project_path,
        "my-game",
        &["acacia-rendering3d", "acacia-script-cs"],
    );

    let sln_path = project_path.join("MyGame.sln");
    assert!(sln_path.exists(), ".sln file should exist");

    let content = std::fs::read_to_string(&sln_path).unwrap();
    assert!(content.contains("MyGame.csproj"));
    assert!(content.contains("FAE04EC0-301F-11D3-BF4B-00C04F79EFBC"));
}
