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

    assert!(project_path.join("test-project.acaprj").exists());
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
    assert_starts_in_automatic_exposure(&project_path);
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
        ignore.lines().any(|line| line == "/caches/"),
        "scaffold must ignore the one tree every import byproduct lands in"
    );
    assert!(
        ignore.lines().any(|line| line == "/.acacia/"),
        "scaffold must ignore the running editor's sessions and job records"
    );
    assert!(
        ignore.lines().any(|line| line == "/NuGet.Config"),
        "scaffold must ignore the NuGet configuration a script build generates for this machine"
    );
    assert!(
        !ignore.lines().any(|line| line.contains("imports")),
        "the tracked import baseline must stay committable in full"
    );
    assert!(!project_path.join("assets/materials").exists());
    assert!(!project_path.join("assets/scripts/csharp").exists());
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

/// The whole path a new project takes: the scaffolded settings reach the real
/// generator through the scaffolded props, and its constants compile against the
/// real engine assembly next to the scaffolded sample script.
#[test]
#[ignore = "builds the managed engine and a scaffolded C# project with dotnet"]
fn a_scaffolded_audio_project_builds_bus_constants_from_its_settings() {
    fn dotnet_build(project: &Path, properties: &[String]) {
        let status = std::process::Command::new("dotnet")
            .arg("build")
            .arg(project)
            .args(["-nodeReuse:false", "-p:UseSharedCompilation=false"])
            .args(properties)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "dotnet build {} failed",
            project.display()
        );
    }

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let managed = workspace.join("dotnet/Acacia");
    dotnet_build(&managed.join("Engine/Acacia.Engine.csproj"), &[]);
    let output = workspace.join("target/dotnet/bin");
    let engine_dll = output.join("Acacia.Engine/Debug/net10.0/Acacia.Engine.dll");

    let dir = tempfile::tempdir().unwrap();
    let feed = dir.path().join("sdk-feed");
    let isolated_home = dir.path().join("home");
    let nuget_packages = isolated_home.join(".nuget/packages");
    std::fs::create_dir_all(&feed).unwrap();
    pack_local_acacia_sdk_for_test(&feed);
    write_isolated_nuget_config_for_test(&isolated_home, &feed);

    let project = dir.path().join("bus-build");
    create_project_with_packages(
        &project,
        "bus-build",
        PackageScaffoldOptions {
            engine_packages: ["acacia-rendering3d", "acacia-audio", "acacia-script-cs"]
                .iter()
                .map(|package| package.to_string())
                .collect(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let scripts = project.join("assets/scripts/csharp");
    std::fs::write(
        scripts.join("BusUse.cs"),
        "namespace BusBuild;\n\npublic static class BusUse\n{\n    public static readonly Acacia.Engine.Audio.AudioBusId Music = ProjectAudioBuses.Music;\n}\n",
    )
    .unwrap();
    let generated = dir.path().join("generated");
    let csproj = scripts.join("BusBuild.csproj");
    let status = std::process::Command::new("dotnet")
        .current_dir(&project)
        .args(["build", "--nologo", "--disable-build-servers"])
        .arg(&csproj)
        .arg("-p:EmitCompilerGeneratedFiles=true")
        .arg(format!("-p:CompilerGeneratedFilesOutputPath={}", generated.display()))
        .arg(format!("-p:AcaciaEngineAssembly={}", engine_dll.display()))
        .arg(format!("-p:AcaciaEntryProject={}", csproj.display()))
        .env("HOME", &isolated_home)
        .env("DOTNET_CLI_HOME", &isolated_home)
        .env("NUGET_PACKAGES", &nuget_packages)
        .status()
        .expect("run dotnet build");
    assert!(status.success(), "dotnet build {} failed", csproj.display());

    let constants = std::fs::read_to_string(generated.join(
        "Acacia.SourceGenerator/Acacia.SourceGenerator.AudioBusesGenerator/ProjectAudioBuses.g.cs",
    ))
    .unwrap();
    for constant in [
        "Master => new(0u)",
        "Music => new(1u)",
        "Sfx => new(2u)",
        "Voice => new(3u)",
        "UI => new(4u)",
    ] {
        assert!(constants.contains(constant), "{constant} in {constants}");
    }
}

#[test]
fn scaffolded_audio_projects_carry_the_default_bus_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("audio-bus-test");

    create_package_project(
        &project_path,
        "audio-bus-test",
        &["acacia-rendering3d", "acacia-audio", "acacia-script-cs"],
    );

    // The bus surface is compiled from the typed settings by a Roslyn generator,
    // so the scaffold's job ends at writing one document both can read.
    let content = std::fs::read_to_string(project_path.join(PROJECT_AUDIO_MIXER_CONFIG)).unwrap();
    assert!(content.starts_with("type = \"acacia.audio.audiomixersettings\""));
    assert!(!content.contains("name = \"Master\""));
    assert!(content.contains("name = \"Music\"\nid = 1"));
    assert!(content.contains("name = \"SFX\"\nid = 2"));
    assert!(content.contains("name = \"Voice\"\nid = 3"));
    assert!(content.contains("name = \"UI\"\nid = 4"));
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

    let error = create_project(&project_path, "existing", ScaffoldOptions::default()).unwrap_err();
    assert!(
        matches!(error, ProjectError::DirectoryExists { ref path } if *path == project_path),
        "{error}"
    );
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
    assert!(project_path.join("force-test.acaprj").exists());
}

#[test]
fn invalid_project_name_preserves_existing_files_even_with_force() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("keep.txt");
    std::fs::write(&marker, "existing project").unwrap();
    let error = create_project(
        dir.path(),
        "Invalid Name",
        ScaffoldOptions {
            force: true,
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(error, ProjectError::InvalidProjectName(_)));
    assert_eq!(std::fs::read_to_string(marker).unwrap(), "existing project");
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
#[cfg(unix)]
fn a_read_only_sample_copies_into_files_its_user_can_edit() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let sample = dir.path().join("sample");
    std::fs::create_dir_all(sample.join("hooks")).unwrap();
    std::fs::write(sample.join("sample.acaprj"), "version = \"0.1.0\"\n").unwrap();
    std::fs::write(sample.join("hooks/pre-commit"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(sample.join("sample.acaprj"), std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::set_permissions(sample.join("hooks/pre-commit"), std::fs::Permissions::from_mode(0o555)).unwrap();
    let project = dir.path().join("project");

    copy_sample_tree(&sample, &project).unwrap();

    let mode = |file: &str| std::fs::metadata(project.join(file)).unwrap().permissions().mode();
    assert_eq!(mode("sample.acaprj") & 0o300, 0o200, "a plain file is writable and not executable");
    assert_eq!(mode("hooks/pre-commit") & 0o300, 0o300, "a hook is writable and executable");
    assert_eq!(
        std::fs::read_to_string(project.join("sample.acaprj")).unwrap(),
        "version = \"0.1.0\"\n"
    );
}

#[test]
fn a_sample_copies_without_the_nuget_config_a_script_build_generated() {
    let dir = tempfile::tempdir().unwrap();
    let sample = dir.path().join("sample");
    std::fs::create_dir_all(sample.join("tools")).unwrap();
    let declaration = "<?xml version=\"1.0\" encoding=\"utf-8\"?>";
    let marker = acacia_paths::nuget_config::GENERATED_NUGET_CONFIG_MARKER;
    let authored = format!("{declaration}\n<configuration />\n");
    std::fs::write(
        sample.join("NuGet.Config"),
        format!("{declaration}\n{marker}\n<configuration />\n"),
    )
    .unwrap();
    std::fs::write(sample.join("tools/nuget.config"), &authored).unwrap();
    let project = dir.path().join("project");

    copy_sample_tree(&sample, &project).unwrap();

    assert!(!project.join("NuGet.Config").exists());
    assert_eq!(std::fs::read_to_string(project.join("tools/nuget.config")).unwrap(), authored);
}

#[test]
fn pre_commit_validates_the_staged_node_without_using_the_merge_driver() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("hook-test");

    create_project(&project_path, "hook-test", ScaffoldOptions::default()).unwrap();

    let content = std::fs::read_to_string(project_path.join("hooks/pre-commit")).unwrap();
    assert!(content.contains("git show \":$file\""));
    assert!(content.contains("acacia check - --path-label \"$file\""));
    assert!(!content.contains("acacia internal merge-driver"));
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
    assert!(content.contains("acacia internal merge-driver %O %A %B --path-label %P"));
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
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        "../.gitconfig"
    );
}

#[test]
fn a_project_goes_without_a_repository_where_git_is_not_installed() {
    let dir = tempfile::tempdir().unwrap();

    init_git_with_program(dir.path(), OsStr::new("acacia-test-missing-git-executable")).unwrap();

    assert!(!dir.path().join(".git").exists());
}

#[test]
fn git_initialization_reports_failed_process() {
    let output = std::process::Command::new("git")
        .arg("acacia-test-invalid-subcommand")
        .output()
        .unwrap();
    let error = require_git_success("initialize", output).unwrap_err();

    assert!(matches!(
        &error,
        ProjectError::GitNonZeroExit { action: "initialize", .. }
    ));
    assert!(error.to_string().starts_with("git failed to initialize project:"));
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
        std::fs::read_to_string(project_path.join("settings/project/physics3d.acaciadata")).unwrap();
    assert!(physics.starts_with("type = \"acacia.physics3d.physicssettings3d\""));

    let layers =
        std::fs::read_to_string(project_path.join("settings/project/render_layers.acaciadata"))
            .unwrap();
    assert!(layers.starts_with("type = \"acacia.app.renderlayersettings\""));

    let sort_layers =
        std::fs::read_to_string(project_path.join("settings/project/sort_layers.acaciadata"))
            .unwrap();
    assert!(sort_layers.starts_with("type = \"acacia.render.sortlayersettings\""));
    assert!(sort_layers.contains("layers = [\"Default\", \"UI\"]"));

    // Scaffolds author no renderer: the plugin-assembled default pipeline is
    // the default, and renderer authoring is a deliberate editor act.
    assert_starts_in_automatic_exposure(&project_path);
    assert!(!project_path.join("assets/rendering").exists());
}

/// A new 3D project's render pipeline settings start the cameras that set no
/// exposure mode in automatic exposure, and name no renderer.
fn assert_starts_in_automatic_exposure(project_path: &Path) {
    let path = project_path.join("settings/project/render_pipeline.acaciadata");
    let settings = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let settings: toml::Table = toml::from_str(&settings).unwrap();
    assert_eq!(
        settings.get("type").and_then(toml::Value::as_str),
        Some("acacia.render.renderpipeline")
    );
    assert_eq!(
        settings
            .get("default_camera3d_exposure_mode")
            .and_then(toml::Value::as_integer),
        Some(1),
        "the Automatic ordinal"
    );
    assert_eq!(settings.len(), 2, "no renderer is authored: {settings:?}");
}

#[test]
fn only_projects_that_draw_3d_author_an_exposure_mode() {
    let dir = tempfile::tempdir().unwrap();
    let rust_3d = dir.path().join("rust-3d");
    create_package_project(&rust_3d, "rust-3d", &["acacia-script-rs", "acacia-rendering3d"]);
    assert_starts_in_automatic_exposure(&rust_3d);

    for (name, packages) in [
        ("only-2d", &["acacia-rendering2d"][..]),
        ("only-rust", &["acacia-script-rs"][..]),
    ] {
        let project = dir.path().join(name);
        create_package_project(&project, name, packages);
        assert!(
            !project
                .join("settings/project/render_pipeline.acaciadata")
                .exists(),
            "{name}"
        );
        assert_eq!(
            project
                .join("settings/project/sort_layers.acaciadata")
                .exists(),
            name == "only-2d",
            "{name}"
        );
    }
}

/// User settings belong to the user, outside the project: a new project
/// carries none, so none are committed or shipped with it.
#[test]
fn scaffolded_projects_carry_no_user_settings() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("user-settings");

    create_package_project(&project_path, "user-settings", &["acacia-rendering3d"]);

    assert!(project_path.join("settings/project").is_dir());
    assert!(!project_path.join("settings/user").exists());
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
            sample_project_path("sample-3d-minimal")
                .unwrap()
                .join("assets/worlds/main.acacia")
        )
        .unwrap(),
        "package selection must preserve the canonical 3D world"
    );

    assert!(project_path
        .join("assets/scripts/csharp/MyGame.csproj")
        .exists());
    assert!(project_path
        .join("assets/scripts/csharp/SampleBehaviour.cs")
        .exists());

    let csproj =
        std::fs::read_to_string(project_path.join("assets/scripts/csharp/MyGame.csproj")).unwrap();
    assert!(csproj.contains("<RootNamespace>MyGame</RootNamespace>"));
    assert!(
        !csproj.contains("engine.props"),
        ".csproj should not reference engine.props"
    );

    let cs = std::fs::read_to_string(project_path.join("assets/scripts/csharp/SampleBehaviour.cs"))
        .unwrap();
    assert!(cs.contains("namespace MyGame.Scripts;"));
    assert!(cs.contains("class SampleBehaviour"));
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
