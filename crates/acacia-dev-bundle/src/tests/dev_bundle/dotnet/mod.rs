use acacia_paths::install::test_runtime_library_name;

use super::*;

#[test]
fn managed_editor_bundle_does_not_copy_the_build_machine_hostfxr_marker() {
    let temp = tempfile::tempdir().unwrap();
    let editor_dir = temp.path().join("managed-editor");
    let bundle_dir = temp.path().join("bundle");
    std::fs::create_dir_all(&editor_dir).unwrap();
    for name in [
        "Acacia.Editor.dll",
        "Acacia.Editor.deps.json",
        "Acacia.Editor.runtimeconfig.json",
    ] {
        std::fs::write(editor_dir.join(name), name).unwrap();
    }
    std::fs::write(
        editor_dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        "/build-machine/private/libhostfxr\n",
    )
    .unwrap();

    copy_managed_editor_bundle(&editor_dir, &bundle_dir).unwrap();

    assert!(bundle_dir.join("Acacia.Editor.runtimeconfig.json").is_file());
    assert!(
        !bundle_dir
            .join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE)
            .exists()
    );
}

fn write_file(root: &Path, path: &str, contents: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// A checkout to build in: its engine output root is its `target`.
fn checkout() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join(".git")).unwrap();
    temp
}

fn root_name(root: &Path, build: &ManagedBuild<'_>, editor: bool) -> String {
    let output_root = build.engine_settings(editor).output_root(&root.join("target"));
    output_root.strip_prefix(root).unwrap().to_str().unwrap().to_string()
}

fn write_outputs(root: &Path, output_root: &str, config: &str, build: &str) {
    write_file(
        root,
        &format!("{output_root}/bin/Acacia.Engine/{config}/net10.0/Acacia.Engine.dll"),
        build,
    );
    write_file(
        root,
        &format!("{output_root}/bin/Acacia.Testing/{config}/net10.0/Acacia.Testing.dll"),
        build,
    );
    for name in [
        "Acacia.Editor.dll",
        "Acacia.Editor.deps.json",
        "Acacia.Editor.runtimeconfig.json",
    ] {
        write_file(
            root,
            &format!("{output_root}/bin/Acacia.Editor/{config}/net10.0/{name}"),
            build,
        );
    }
}

fn write_tools(root: &Path) {
    write_file(
        root,
        "target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll",
        "generator",
    );
    write_file(
        root,
        "target/dotnet/bin/Acacia.Weaver/Debug/net10.0/Acacia.Weaver.dll",
        "weaver",
    );
    write_file(
        root,
        &format!(
            "target/dotnet/nuget/{}",
            acacia_scripting_build::acacia_sdk_nupkg_name(acacia_engine_identity::ENGINE_VERSION)
        ),
        "sdk-nupkg",
    );
}

#[test]
fn a_selection_bundle_takes_the_engine_and_editor_its_build_wrote_apart() {
    let temp = checkout();
    let root = temp.path();
    let selection = "ACACIA_ENGINE_PACKAGE_ACACIA_UI";
    let selected = ManagedBuild {
        config: "Debug",
        defines: selection,
    };
    let selected_root = root_name(root, &selected, true);
    assert_ne!(selected_root, "target/dotnet");
    for (output_root, build) in [("target/dotnet", "whole"), (selected_root.as_str(), "selection")] {
        write_outputs(root, output_root, "Debug", build);
    }
    write_tools(root);
    let test_runtime_path = format!("target/release/{}", test_runtime_library_name());
    write_file(root, &test_runtime_path, "test runtime");
    let test_runtime = root.join(test_runtime_path);

    let bundle_dir = root.join("bundle");
    for (defines, build) in [("", "whole"), (selection, "selection")] {
        let managed = ManagedBuild {
            config: "Debug",
            defines,
        };
        copy_dotnet_bundle(
            root,
            &bundle_dir,
            managed,
            &[BundleArtifact::ManagedEditor],
            &test_runtime,
        )
        .unwrap();
        let read = |name: &str| std::fs::read_to_string(bundle_dir.join(name)).unwrap();
        for name in [
            "Acacia.Engine.dll",
            "Acacia.Testing.dll",
            "Acacia.Editor.dll",
            "Acacia.Editor.deps.json",
        ] {
            assert_eq!(read(name), build, "{name} for the defines `{defines}`");
        }
        assert_eq!(read("Acacia.SourceGenerator.dll"), "generator");
        assert_eq!(read("Acacia.Weaver.dll"), "weaver");
        assert_eq!(read(&test_runtime_library_name()), "test runtime");
        let nupkg_name = acacia_scripting_build::acacia_sdk_nupkg_name(acacia_engine_identity::ENGINE_VERSION);
        assert_eq!(
            std::fs::read_to_string(bundle_dir.join("nuget").join(nupkg_name)).unwrap(),
            "sdk-nupkg"
        );
    }
}

#[test]
fn an_engine_only_bundle_takes_the_player_engine_not_the_whole_engines_editor_build() {
    let temp = checkout();
    let root = temp.path();
    let whole = ManagedBuild {
        config: "Debug",
        defines: "",
    };
    let player_root = root_name(root, &whole, false);
    assert_ne!(player_root, "target/dotnet");
    write_outputs(root, "target/dotnet", "Debug", "editor build");
    write_outputs(root, &player_root, "Debug", "player build");
    write_tools(root);

    let test_runtime = root.join("test-runtime");
    std::fs::write(&test_runtime, "test runtime").unwrap();

    let bundle_dir = root.join("bundle");
    copy_dotnet_bundle(
        root,
        &bundle_dir,
        whole,
        &[BundleArtifact::ManagedEngine],
        &test_runtime,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(bundle_dir.join("Acacia.Engine.dll")).unwrap(),
        "player build"
    );
}

#[cfg(unix)]
mod launcher {
    use super::*;

    const RECORD_AND_EXIT: &str = "echo \"$*\" >> \"$FAKE_DOTNET_LOG\"; exit \"$FAKE_DOTNET_EXIT\"";

    fn fake_dotnet<'a>(log: &'a Path, exit: i32) -> impl Fn(&Path) -> Result<Command, BundleError> + 'a {
        move |root| {
            let mut command = Command::new("sh");
            command
                .current_dir(root)
                .args(["-c", RECORD_AND_EXIT, "dotnet"])
                .env("FAKE_DOTNET_LOG", log)
                .env("FAKE_DOTNET_EXIT", exit.to_string());
            Ok(command)
        }
    }

    fn calls(log: &Path) -> Vec<String> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn project_call(verb: &str, root: &Path, project: &str, settings: &EngineBuildSettings<'_>) -> String {
        let output_root = settings.output_root(&root.join("target"));
        format!(
            "{verb} {}/{project} -c Debug --nologo -v quiet {}",
            root.display(),
            settings.msbuild_arguments(&output_root).join(" ")
        )
    }

    const GENERATOR: &str = "dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj";
    const ENGINE: &str = "dotnet/Acacia/Engine/Acacia.Engine.csproj";
    const TESTING: &str = "dotnet/Acacia/Testing/Acacia.Testing.csproj";
    const EDITOR: &str = "dotnet/Acacia/Editor/Acacia.Editor.csproj";
    const WEAVER: &str = "dotnet/Acacia/Weaver/Acacia.Weaver.csproj";
    const SDK: &str = "dotnet/Acacia/Sdk/Acacia.Sdk.csproj";

    fn testing_build_call(root: &Path, settings: &EngineBuildSettings<'_>) -> String {
        let output_root = settings.output_root(&root.join("target"));
        let engine_dll = output_root.join("bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll");
        format!(
            "build {}/{TESTING} -c Debug --nologo -v quiet {} {}",
            root.display(),
            acacia_scripting_build::msbuild_property_arg("AcaciaTestingEngineDll", &engine_dll.to_string_lossy()),
            settings.msbuild_arguments(&output_root).join(" ")
        )
    }

    fn sdk_pack_call(root: &Path) -> String {
        let output_root = WHOLE_ENGINE.output_root(&root.join("target"));
        format!(
            "pack {}/{SDK} -c Debug --nologo -v quiet -o {}/target/dotnet/nuget -p:Version={} {}",
            root.display(),
            root.display(),
            acacia_engine_identity::ENGINE_VERSION,
            WHOLE_ENGINE.msbuild_arguments(&output_root).join(" ")
        )
    }

    const SELECTION: ManagedBuild<'static> = ManagedBuild {
        config: "Debug",
        defines: "ACACIA_ENGINE_PACKAGE_ACACIA_UI",
    };

    #[test]
    fn a_dotnet_that_fails_surfaces_its_exit_status_and_a_blocked_root_surfaces_its_lock_error() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let log = root.join("log");
        let args = ["build".to_string()];

        let target = root.join("target");
        let error = run_dotnet_status(&fake_dotnet(&log, 3), root, &target, &WHOLE_ENGINE, &args).unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::NonZeroExit { status, .. } if status.code() == Some(3)
            ),
            "{error}"
        );

        run_dotnet_status(&fake_dotnet(&log, 0), root, &target, &WHOLE_ENGINE, &args).unwrap();
        assert!(root.join("target/dotnet/.lock").is_file());
        assert_eq!(
            calls(&log).last().unwrap(),
            &project_call_without_project("build", root)
        );

        let blocked = tempfile::tempdir().unwrap();
        write_file(blocked.path(), "target/dotnet", "a file where the root belongs");
        let error = run_dotnet_status(
            &fake_dotnet(&log, 0),
            blocked.path(),
            &blocked.path().join("target"),
            &WHOLE_ENGINE,
            &args,
        )
        .unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::DotnetOutput(ref err)
                    if matches!(
                        err.as_ref(),
                        acacia_scripting_build::DotnetOutputError::IO { root, .. }
                            if *root == blocked.path().join("target/dotnet")
                    )
            ),
            "{error}"
        );

        let error = run_dotnet_status(
            &|_| Err(BundleError::DesktopHostRequired),
            root,
            &target,
            &WHOLE_ENGINE,
            &args,
        )
        .unwrap_err();
        assert!(matches!(error, BundleError::DesktopHostRequired), "{error}");
    }

    fn project_call_without_project(verb: &str, root: &Path) -> String {
        format!(
            "{verb} {}",
            WHOLE_ENGINE
                .msbuild_arguments(&WHOLE_ENGINE.output_root(&root.join("target")))
                .join(" ")
        )
    }

    #[test]
    fn a_clean_cleans_each_project_in_the_root_its_build_wrote() {
        let temp = checkout();
        let root = temp.path();
        let log = root.join("log");
        let selected = SELECTION.engine_settings(true);

        clean_dotnet(&fake_dotnet(&log, 0), root, SELECTION, &[BundleArtifact::ManagedEditor]).unwrap();

        assert_eq!(
            calls(&log),
            [
                project_call("clean", root, GENERATOR, &WHOLE_ENGINE),
                project_call("clean", root, ENGINE, &selected),
                project_call("clean", root, TESTING, &selected),
                project_call("clean", root, WEAVER, &WHOLE_ENGINE),
                project_call("clean", root, SDK, &WHOLE_ENGINE),
                project_call("clean", root, EDITOR, &selected),
            ]
        );
        let target = root.join("target");
        assert_ne!(selected.output_root(&target), WHOLE_ENGINE.output_root(&target));

        let error = clean_dotnet(&fake_dotnet(&log, 5), root, SELECTION, &[BundleArtifact::ManagedEngine]).unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::NonZeroExit {
                    ref args,
                    status,
                    ..
                } if args.first().map(String::as_str) == Some("clean") && status.code() == Some(5)
            ),
            "{error}"
        );
    }

    #[test]
    fn a_build_builds_the_tools_whole_and_the_engine_and_editor_in_the_selections_root() {
        let temp = checkout();
        let root = temp.path();
        let log = root.join("log");

        build_dotnet(&fake_dotnet(&log, 0), root, SELECTION, &[BundleArtifact::ManagedEngine]).unwrap();
        let engine_only = SELECTION.engine_settings(false);
        assert_eq!(
            calls(&log),
            [
                project_call("build", root, GENERATOR, &WHOLE_ENGINE),
                project_call("build", root, ENGINE, &engine_only),
                testing_build_call(root, &engine_only),
                project_call("build", root, WEAVER, &WHOLE_ENGINE),
                sdk_pack_call(root),
            ]
        );

        std::fs::remove_file(&log).unwrap();
        build_dotnet(&fake_dotnet(&log, 0), root, SELECTION, &[BundleArtifact::ManagedEditor]).unwrap();
        let with_editor = SELECTION.engine_settings(true);
        assert_eq!(
            calls(&log),
            [
                project_call("build", root, GENERATOR, &WHOLE_ENGINE),
                project_call("build", root, ENGINE, &with_editor),
                project_call("build", root, EDITOR, &with_editor),
                testing_build_call(root, &with_editor),
                project_call("build", root, WEAVER, &WHOLE_ENGINE),
                sdk_pack_call(root),
            ]
        );

        std::fs::remove_file(&log).unwrap();
        build_dotnet(&fake_dotnet(&log, 0), root, SELECTION, &[]).unwrap();
        assert!(calls(&log).is_empty());

        let error = build_dotnet(&fake_dotnet(&log, 7), root, SELECTION, &[BundleArtifact::ManagedEngine]).unwrap_err();
        assert!(
            matches!(
                error,
                BundleError::NonZeroExit {
                    ref args,
                    status,
                    ..
                } if args.first().map(String::as_str) == Some("build") && status.code() == Some(7)
            ),
            "{error}"
        );
    }

    #[test]
    fn a_source_with_no_output_root_fails_before_dotnet_runs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let log = root.join("log");
        let artifacts = [BundleArtifact::ManagedEditor];
        let bundle_dir = root.join("bundle");
        std::fs::create_dir_all(&bundle_dir).unwrap();

        for error in [
            build_dotnet(&fake_dotnet(&log, 0), root, SELECTION, &artifacts).unwrap_err(),
            clean_dotnet(&fake_dotnet(&log, 0), root, SELECTION, &artifacts).unwrap_err(),
            copy_dotnet_bundle(root, &bundle_dir, SELECTION, &artifacts, &root.join("test-runtime")).unwrap_err(),
        ] {
            assert!(
                matches!(
                    error,
                    BundleError::EngineOutputRoot(acacia_paths::AcaciaPathError::UnreadableEngineStamp { .. })
                ),
                "{error}"
            );
        }
        assert!(calls(&log).is_empty());
        assert!(bundle_dir.is_dir(), "a failed copy leaves the bundle as it was");
        assert!(!root.join("target").exists());
    }
}
