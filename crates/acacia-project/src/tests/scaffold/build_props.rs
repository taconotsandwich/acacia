#[test]
#[ignore = "requires the pinned .NET SDK"]
fn output_props_build_project_references_without_engine_dlls() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("managed project");
    create_package_project(&project, "managed-project", &["acacia-script-cs"]);
    let entry = project.join("assets/scripts/Game/Game.csproj");
    let library = project.join("assets/scripts/Core/Core.csproj");
    for (csproj, reference) in [
        (
            &entry,
            r#"<ItemGroup><ProjectReference Include="../Core/Core.csproj" /></ItemGroup>"#,
        ),
        (&library, ""),
    ] {
        std::fs::create_dir_all(csproj.parent().unwrap()).unwrap();
        std::fs::write(csproj, format!(
            r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>{reference}</Project>"#
        )).unwrap();
    }
    std::fs::write(library.with_file_name("Core.cs"), "public class Core { }").unwrap();
    std::fs::write(
        entry.with_file_name("Game.cs"),
        "public class Game : Core { }",
    )
    .unwrap();
    let output = std::process::Command::new("dotnet")
        .current_dir(&project)
        .args([
            "build",
            "--nologo",
            "--disable-build-servers",
            "-v",
            "quiet",
        ])
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let cache = acacia_paths::project_cache_dir(&project).join("scripts");
    for csproj in [&entry, &library] {
        let name = csproj.file_stem().unwrap().to_str().unwrap();
        assert!(cache
            .join(format!("bin/{name}/Debug/net10.0/{name}.dll"))
            .is_file());
        assert!(cache
            .join(format!("obj/{name}/project.assets.json"))
            .is_file());
        assert!(!csproj.parent().unwrap().join("bin").exists());
        assert!(!csproj.parent().unwrap().join("obj").exists());
    }
}

#[test]
#[ignore = "requires the pinned .NET SDK; run breadth.acacia-project.managed-output-exclusions"]
fn redirected_outputs_exclude_conventional_bin_and_obj_compile_items() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("managed output exclusions");
    let scripts = project_path.join("assets/scripts/csharp");
    let entry = scripts.join("Game.csproj");
    let library = scripts.join("Core/Moment.Core.csproj");
    for csproj in [&entry, &library] {
        std::fs::create_dir_all(csproj.parent().unwrap()).unwrap();
        std::fs::write(
            csproj,
            r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
  </PropertyGroup>
</Project>"#,
        )
        .unwrap();
    }
    write_dotnet_global_json(&project_path).unwrap();
    let sdk_policy: serde_json::Value = serde_json::from_str(PINNED_GLOBAL_JSON).unwrap();
    let authored = [
        "Game.cs",
        "Properties/AssemblyInfo.cs",
        "Core/Core.cs",
        "Core/Properties/AssemblyInfo.cs",
        "binary/Keep.cs",
        "objects/Keep.cs",
    ];
    let generated = [
        "obj/Debug/net10.0/.NETCoreApp,Version=v10.0.AssemblyAttributes.cs",
        "obj/Debug/net10.0/Game.AssemblyInfo.cs",
        "bin/Debug/net10.0/Generated.cs",
        "Core/obj/Debug/net10.0/.NETCoreApp,Version=v10.0.AssemblyAttributes.cs",
        "Core/obj/Debug/net10.0/Moment.Core.AssemblyInfo.cs",
        "Core/bin/Release/net10.0/Generated.cs",
    ];
    for source in authored.iter().chain(&generated).chain(&[
        "Excluded.cs",
        "Core/Excluded.cs",
        "Tests/GameTests.cs",
    ]) {
        let path = scripts.join(source);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            "[assembly: System.Reflection.AssemblyMetadata(\"fixture\", \"kept\")]\n",
        )
        .unwrap();
    }
    let paths = EnginePaths {
        engine_dll: dir.path().join("Acacia.Engine.dll"),
        source_generator_dll: None,
        weaver_dll: None,
        editor_dll: None,
    };
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap();
    generate_directory_build_props(&project_path, &paths, &packages, Some(&entry), &[]).unwrap();
    // Seed an existing exclusion before the generated props, as a build wrapper can.
    let wrapper = project_path.join("Evaluation.props");
    std::fs::write(
        &wrapper,
        r#"<Project>
  <PropertyGroup>
    <DefaultItemExcludes>$(DefaultItemExcludes);**/Excluded.cs</DefaultItemExcludes>
  </PropertyGroup>
  <Import Project="Directory.Build.props" />
</Project>"#,
    )
    .unwrap();

    for csproj in [&library, &entry] {
        for test_assembly in [false, true] {
            let output = std::process::Command::new("dotnet")
                .current_dir(&project_path)
                .args(["msbuild", "-nologo", "-maxCpuCount:1", "-nodeReuse:false"])
                .arg(csproj)
                .arg("-getItem:Compile")
                .arg("-getProperty:BaseOutputPath,BaseIntermediateOutputPath,GenerateAssemblyInfo,GenerateTargetFrameworkAttribute,NETCoreSdkVersion")
                .arg(format!("-p:DirectoryBuildPropsPath={}", wrapper.display()))
                .arg(format!("-p:AcaciaTestAssembly={test_assembly}"))
                .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
                .env("DOTNET_NOLOGO", "1")
                .output()
                .expect("evaluate generated build props with the .NET SDK");
            assert!(
                output.status.success(),
                "MSBuild evaluation failed for {} (test={test_assembly}):\n{}\n{}",
                csproj.display(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let evaluated: serde_json::Value = serde_json::from_slice(&output.stdout)
                .expect("MSBuild Compile items and properties as JSON");
            let mut compile = evaluated["Items"]["Compile"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["Identity"].as_str().unwrap().replace('\\', "/"))
                .collect::<Vec<_>>();
            let mut expected = if csproj == &entry {
                authored
                    .iter()
                    .map(|path| path.to_string())
                    .collect::<Vec<_>>()
            } else {
                vec![
                    "Core.cs".to_string(),
                    "Properties/AssemblyInfo.cs".to_string(),
                ]
            };
            if test_assembly && csproj == &entry {
                expected.push("Tests/GameTests.cs".to_string());
            }
            compile.sort();
            expected.sort();
            assert_eq!(
                compile,
                expected,
                "Compile items for {} (test={test_assembly})",
                csproj.display()
            );
            let properties = &evaluated["Properties"];
            assert_eq!(
                properties["NETCoreSdkVersion"], sdk_policy["sdk"]["version"],
                "MSBuild must evaluate with Acacia's pinned SDK"
            );
            for (property, directory) in [
                ("BaseOutputPath", "bin"),
                ("BaseIntermediateOutputPath", "obj"),
            ] {
                let actual = PathBuf::from(properties[property].as_str().unwrap());
                let expected = acacia_paths::project_cache_dir(&project_path)
                    .join("scripts")
                    .join(directory)
                    .join(csproj.file_stem().unwrap());
                assert_eq!(actual, expected, "{property}");
            }
            for property in ["GenerateAssemblyInfo", "GenerateTargetFrameworkAttribute"] {
                assert_eq!(properties[property], "true", "{property}");
            }
        }
    }
    for source in generated {
        assert!(scripts.join(source).is_file(), "preserve existing {source}");
    }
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
        editor_dll: None,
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
    // Plural descriptor sources reach Roslyn as globs and naturally contribute
    // no items when their trees are empty.
    for generator_input in [
        Path::new("assets").join("**").join("*.acaciadata"),
        Path::new("caches")
            .join("bindings")
            .join("morphs")
            .join("**")
            .join("*.acaciadata"),
    ] {
        assert!(
            content.contains(&format!(
                "<AdditionalFiles Include=\"{}\" />",
                project_path.join(&generator_input).display()
            )),
            "Directory.Build.props must expose {} to the generators",
            generator_input.display()
        );
    }
    assert!(!content.contains(PROJECT_AUDIO_MIXER_CONFIG));
    // The generators name their output namespace after the project's
    // RootNamespace, which only reaches them through a CompilerVisibleProperty.
    assert!(
        content.contains("<CompilerVisibleProperty Include=\"RootNamespace\" />"),
        "Directory.Build.props must make RootNamespace visible to the generators"
    );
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
    assert!(content.contains("Filename)' == 'Acacia.Engine'"));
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
fn audio_generator_input_requires_the_package_and_authored_source() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("audio-generator-input");
    std::fs::create_dir_all(&project_path).unwrap();
    let paths = EnginePaths {
        engine_dll: dir.path().join("Acacia.Engine.dll"),
        source_generator_dll: Some(dir.path().join("Acacia.SourceGenerator.dll")),
        weaver_dll: None,
        editor_dll: None,
    };
    let without_audio =
        acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap();
    let with_audio = acacia_engine_packages::resolve_engine_packages([
        "acacia-script-cs",
        "acacia-audio",
    ])
    .unwrap();
    let audio_path = project_path.join(PROJECT_AUDIO_MIXER_CONFIG);
    let audio_item = format!("<AdditionalFiles Include=\"{}\" />", audio_path.display());
    let generate = |packages| {
        generate_directory_build_props(&project_path, &paths, packages, None, &[]).unwrap();
        std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap()
    };

    assert!(!generate(&without_audio).contains(&audio_item));
    assert!(!generate(&with_audio).contains(&audio_item));

    std::fs::create_dir_all(audio_path.parent().unwrap()).unwrap();
    std::fs::write(&audio_path, "type = \"AudioMixerSettings\"\n").unwrap();

    assert!(!generate(&without_audio).contains(&audio_item));
    assert!(generate(&with_audio).contains(&audio_item));
}

#[test]
fn editor_builds_reference_the_acacia_editor_beside_the_engine() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("editor-reference");
    std::fs::create_dir_all(&project_path).unwrap();
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap();
    let generate = |editor_dll: Option<PathBuf>| {
        let paths = EnginePaths {
            engine_dll: engine_dll.clone(),
            source_generator_dll: None,
            weaver_dll: None,
            editor_dll,
        };
        generate_directory_build_props(&project_path, &paths, &packages, None, &[]).unwrap();
        std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap()
    };
    let editor_define = "<PropertyGroup Condition=\"'$(AcaciaEditor)' == 'true'\">\n    \
         <DefineConstants>$(DefineConstants);ACACIA_EDITOR</DefineConstants>\n  </PropertyGroup>";

    assert_eq!(editor_dll_beside(&engine_dll), None);
    let without_editor = generate(editor_dll_beside(&engine_dll));
    assert!(!without_editor.contains("Acacia.Editor"));
    assert!(without_editor.contains(editor_define));

    let editor_dll = dir.path().join("Acacia.Editor.dll");
    std::fs::write(&editor_dll, b"editor").unwrap();
    assert_eq!(editor_dll_beside(&engine_dll), Some(editor_dll.clone()));
    let with_editor = generate(editor_dll_beside(&engine_dll));
    assert!(with_editor.contains(&format!(
        "<Reference Include=\"Acacia.Editor\" Condition=\"'$(AcaciaEditor)' == 'true'\">\n      \
         <HintPath>{}</HintPath>\n      <Private>false</Private>\n    </Reference>",
        editor_dll.display()
    )));
    assert!(with_editor.contains(editor_define));
}

#[test]
fn builds_outside_release_define_acacia_debug() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("debug-define");
    std::fs::create_dir_all(&project_path).unwrap();
    let paths = EnginePaths {
        engine_dll: dir.path().join("Acacia.Engine.dll"),
        source_generator_dll: None,
        weaver_dll: None,
        editor_dll: None,
    };
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap();

    generate_directory_build_props(&project_path, &paths, &packages, None, &[]).unwrap();
    let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();

    // `!= 'Release'`, not `== 'Debug'`: the props load before the SDK
    // defaults an unnamed Configuration to Debug.
    assert!(content.contains(
        "<PropertyGroup Condition=\"'$(Configuration)' != 'Release'\">\n    \
         <DefineConstants>$(DefineConstants);ACACIA_DEBUG</DefineConstants>\n  </PropertyGroup>"
    ));
    assert_eq!(content.matches("ACACIA_DEBUG").count(), 1);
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
        editor_dll: None,
    };

    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap();
    generate_directory_build_props(&project_path, &paths, &packages, None, &[]).unwrap();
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
        editor_dll: None,
    };
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-script-cs"]).unwrap();

    generate_directory_build_props(
        &project_path,
        &paths,
        &packages,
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
    assert!(content.contains("Filename)' == 'Acacia.Engine'"));
}

#[test]
fn new_project_declares_three_schemes_and_lists_input_settings_as_an_additional_file() {
    let dir = tempfile::tempdir().unwrap();
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    let generator_dll = dir.path().join("Acacia.SourceGenerator.dll");
    std::fs::write(&engine_dll, b"fake-dll").unwrap();
    std::fs::write(&generator_dll, b"fake-analyzer").unwrap();
    let paths = EnginePaths {
        engine_dll,
        source_generator_dll: Some(generator_dll),
        weaver_dll: None,
        editor_dll: None,
    };
    let scaffold = |name: &str, packages: &[&str]| {
        let project = dir.path().join(name);
        create_project_with_packages(
            &project,
            name,
            PackageScaffoldOptions {
                engine_packages: packages.iter().map(|package| package.to_string()).collect(),
                skip_git_init: true,
                engine_paths: Some(&paths),
                ..Default::default()
            },
        )
        .unwrap();
        let props = std::fs::read_to_string(project.join("Directory.Build.props")).unwrap();
        (project, props)
    };

    let (project, props) = scaffold("input-schemes", &["acacia-input", "acacia-script-cs"]);
    let settings_path = project.join("settings/project/input.acaciadata");
    let settings = std::fs::read_to_string(&settings_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let schemes = settings["input"]["schemes"].as_table().unwrap();
    let declared = schemes
        .iter()
        .map(|(name, scheme)| (name, scheme.get("default").and_then(|item| item.as_bool())))
        .collect::<Vec<_>>();
    assert_eq!(
        declared,
        [("KeyboardMouse", Some(true)), ("Gamepad", None), ("Touch", None)]
    );
    assert!(
        props.contains(&format!(
            "<AdditionalFiles Include=\"{}\" />",
            settings_path.display()
        )),
        "the ControlSchemes generator reads the input settings through the props"
    );

    let (_, props) = scaffold("no-input-schemes", &["acacia-script-cs"]);
    assert!(!props.contains("input.acaciadata"));
}

#[test]
fn input_generator_receives_builtin_and_referenced_provider_layouts() {
    check_input_layout_sources(false);
}

#[test]
fn relative_provider_layout_is_resolved_from_the_project() {
    check_input_layout_sources(true);
}

fn check_input_layout_sources(relative: bool) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("game");
    std::fs::create_dir_all(&project).unwrap();
    let provider = dir.path().join("provider/Provider.csproj");
    let layout = provider.parent().unwrap().join("layouts/SpecialPad.acaciadata");
    std::fs::create_dir_all(layout.parent().unwrap()).unwrap();
    std::fs::write(&provider, "<Project />").unwrap();
    std::fs::write(&layout, "type = \"InputDeviceLayoutAsset\"\nname = \"SpecialPad\"\ncontrols = []\n").unwrap();
    let paths = EnginePaths {
        engine_dll: dir.path().join("Acacia.Engine.dll"),
        source_generator_dll: None,
        weaver_dll: None,
        editor_dll: None,
    };
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-input", "acacia-script-cs"])
            .unwrap();
    generate_directory_build_props(&project, &paths, &packages, None, &[if relative { PathBuf::from("../provider/Provider.csproj") } else { provider }]).unwrap();
    let props = std::fs::read_to_string(project.join("Directory.Build.props")).unwrap();
    assert!(props.contains(&format!(
        "<AdditionalFiles Include=\"{}\" />",
        layout.canonicalize().unwrap().display()
    )));
    assert!(props.contains("<CompilerVisibleProperty Include=\"MSBuildProjectDirectory\" />"));
    assert!(props.contains("<AdditionalFiles Include=\"$(MSBuildProjectDirectory)/layouts/**/*.acaciadata\" Exclude=\"@(AdditionalFiles)\" />"));
    let layouts = acacia_paths::project_cache_dir(&project).join("input/layouts");
    for name in ["Keyboard", "Mouse", "Gamepad", "TouchScreen"] {
        let path = layouts.join(format!("{name}.acaciadata"));
        let source = std::fs::read_to_string(&path).expect("built-in layout is available to Roslyn");
        let document = source.parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(document["type"].as_str(), Some("InputDeviceLayoutAsset"));
        assert_eq!(document["name"].as_str(), Some(name));
        assert!(props.contains(&format!(
            "<AdditionalFiles Include=\"{}\" />",
            path.display()
        )));
    }
}
